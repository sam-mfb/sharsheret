//! The graphers and evaluators a command can select, and the contract for
//! supplying them. The program supplies the implementations that exist;
//! tests supply stand-ins.

use graph_evaluator::GraphEvaluator;
use graph_evaluator_llm::{
    AnthropicClient, AnthropicConfig, ClusterPlan, EvaluatorSettings, LlmEvaluator, ProjectFiles,
    RetryingClient, StderrLog, ThreadPause, UreqTransport,
};
use graph_evaluator_manual::checkout::CheckoutLines;
use graph_evaluator_manual::evaluator::{AgentRunner, ManualEvaluator, ReturnAtOnce, Settings};
use graph_evaluator_manual::runners::{
    ClaudeCode, SystemPause, SystemProcesses, WaitForSubmission, suggested_claude_args,
};
use graph_evaluator_manual::store::{DirStore, WorkbookReader};
use project_graph::{BuildSelection, ProjectGrapher};
use project_graph_rust::{
    PINNED_TOOLCHAIN, RustGrapher, RustGrapherSettings, ToolchainCargo, build_driver,
};
use project_graph_typescript::{GitRevision, NodeCollector, TraceLimits, TypeScriptGrapher};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

/// The language of the project to map. Each has its own grapher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Language {
    Rust {
        /// Where the grapher builds its rustc driver and compiles the
        /// project, kept between runs.
        cache: PathBuf,
        /// Outside crates whose routes the graph leaves out.
        excluded: Vec<String>,
    },
    TypeScript {
        /// Outside packages whose routes the graph leaves out.
        excluded: Vec<String>,
    },
}

/// The crates `sst map` leaves out of a Rust graph unless told otherwise:
/// the toolchain's `std`, `core` and `alloc`, and the third-party crates
/// that shape the language in this project's principles (rule 7 of
/// `principles/RUST.md`). Their routes say a crate uses the language, which
/// every crate does.
pub const DEFAULT_RUST_EXCLUDED: [&str; 9] = [
    "std",
    "core",
    "alloc",
    "thiserror",
    "futures",
    "serde",
    "serde_json",
    "tokio",
    "tokio-util",
];

/// The packages `sst map` leaves out of a TypeScript graph unless told
/// otherwise: none.
pub const DEFAULT_TYPESCRIPT_EXCLUDED: [&str; 0] = [];

/// Who judges the graph, and what they need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvaluatorChoice {
    /// A person or agent, answering in a workbook with `sst eval`.
    Manual {
        /// The directory holding the workbook and its answers.
        workbook: PathBuf,
        /// Who answers it while `sst map` runs.
        agent: Agent,
        /// An older workbook directory (read-only) to copy still-valid answers
        /// from when starting a fresh workbook.
        reuse_answers: Option<PathBuf>,
    },
    /// A language model.
    Llm,
}

/// What the evaluator is told about the map's layers before it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerPlan {
    /// The evaluator proposes the layers.
    Proposed,
    /// The layers are fixed in advance.
    Fixed {
        /// The layers from top to bottom.
        layers: Vec<String>,
        /// Each module's layer in an earlier map, by module identifier,
        /// shown to the evaluator as a hint.
        previous: BTreeMap<String, String>,
    },
}

/// The evaluators' cluster plan for a layer plan. Fails on a fixed list
/// that is empty, has a blank name or repeats one.
fn cluster_plan(plan: &LayerPlan) -> Result<ClusterPlan, Unavailable> {
    match plan {
        LayerPlan::Proposed => Ok(ClusterPlan::proposed()),
        LayerPlan::Fixed { layers, previous } => {
            ClusterPlan::fixed(layers.clone(), previous.clone())
                .map_err(|error| Unavailable(format!("the layers cannot be fixed: {error}")))
        }
    }
}

/// Who answers a manual evaluation's workbook while `sst map` runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    /// No one: `sst map` writes the workbook and stops. Run it again after
    /// the answers are submitted.
    None,
    /// A person or an agent started by hand: `sst map` shows the request and
    /// waits for the submission.
    Wait,
    /// Claude Code, run in the project directory. `sst` must be on `PATH`
    /// so it can run `sst eval`.
    Claude,
}

/// How often `--agent wait` checks for a submission.
pub const WAIT_INTERVAL: Duration = Duration::from_secs(5);
/// How long `--agent wait` waits before stopping with the answers kept.
pub const WAIT_LIMIT: Duration = Duration::from_secs(4 * 60 * 60);

/// Supplies the selected grapher and evaluator. Both are asked for before
/// any analysis starts, so a missing piece or setting fails early.
pub trait Implementations {
    fn grapher(&self, language: &Language) -> Result<Box<dyn ProjectGrapher>, Unavailable>;
    /// `selection` is the build being mapped, for evaluators that read the
    /// project's source. `layers` says whether the layers are fixed in
    /// advance, and gives each module's earlier layer.
    fn evaluator(
        &self,
        choice: &EvaluatorChoice,
        selection: &BuildSelection,
        layers: &LayerPlan,
    ) -> Result<Box<dyn GraphEvaluator>, Unavailable>;
}

/// The selected implementation cannot be supplied, such as one not built yet
/// or one missing its configuration.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct Unavailable(pub String);

/// The most routes on one page of a workbook piece.
pub const WORKBOOK_PAGE_SIZE: usize = 40;

/// How a person or agent runs the answer commands for the workbook at
/// `workbook`, as shell text. The path is quoted when it holds anything but
/// letters, digits and `/._-`.
pub fn eval_command(workbook: &Path) -> String {
    format!(
        "sst eval --workbook {}",
        shell_word(&workbook.display().to_string())
    )
}

fn shell_word(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
    if plain {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// How long one request to the model may take.
pub const MODEL_TIMEOUT: Duration = Duration::from_secs(600);
/// The waits before each retry of a request that failed for a passing reason.
pub const MODEL_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(8),
    Duration::from_secs(30),
];
/// The most lines of one source excerpt shown to the model.
pub const EXCERPT_LINES: usize = 40;

/// The implementations in this build of the program, with the tools they
/// run found on `PATH`.
pub struct Installed {
    /// The Claude API key for `--evaluator llm`, if one was given.
    pub anthropic_api_key: Option<String>,
    /// Machine-specific local paths (such as the user's home directory) to
    /// refuse in manual evaluation answers.
    pub local_paths: Vec<String>,
}

impl Implementations for Installed {
    fn grapher(&self, language: &Language) -> Result<Box<dyn ProjectGrapher>, Unavailable> {
        match language {
            Language::Rust { cache, excluded } => {
                // Builds the driver the first time; later runs reuse it.
                let driver = build_driver(PINNED_TOOLCHAIN, &cache.join("driver"))
                    .map_err(|e| Unavailable(format!("building the Rust grapher's driver: {e}")))?;
                Ok(Box::new(RustGrapher::new(
                    ToolchainCargo {
                        toolchain: PINNED_TOOLCHAIN.into(),
                        driver,
                        work_dir: cache.join("work"),
                    },
                    RustGrapherSettings {
                        excluded: excluded.clone(),
                    },
                )))
            }
            Language::TypeScript { excluded } => Ok(Box::new(TypeScriptGrapher::new(
                Box::new(NodeCollector::bundled("node".into())),
                Box::new(GitRevision { git: "git".into() }),
                TraceLimits::STANDARD,
                excluded.clone(),
            ))),
        }
    }

    fn evaluator(
        &self,
        choice: &EvaluatorChoice,
        selection: &BuildSelection,
        layers: &LayerPlan,
    ) -> Result<Box<dyn GraphEvaluator>, Unavailable> {
        let clusters = cluster_plan(layers)?;
        match choice {
            EvaluatorChoice::Manual {
                workbook,
                agent,
                reuse_answers,
            } => {
                if let Some(old_workbook) = reuse_answers {
                    if same_directory(workbook, old_workbook) {
                        return Err(Unavailable(format!(
                            "--reuse-answers must point to a different directory than --workbook ({})",
                            workbook.display()
                        )));
                    }
                    let reader = DirStore::new(old_workbook.clone());
                    match reader.load_workbook() {
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            return Err(Unavailable(format!(
                                "there is no workbook to reuse answers from at {}",
                                old_workbook.display()
                            )));
                        }
                        Err(error) => {
                            return Err(Unavailable(format!(
                                "reading workbook to reuse answers from: {error}"
                            )));
                        }
                    }
                }
                let runner: Box<dyn AgentRunner> = match agent {
                    Agent::None => Box::new(ReturnAtOnce),
                    Agent::Wait => Box::new(
                        WaitForSubmission::new(
                            Box::new(DirStore::new(workbook.clone())),
                            Box::new(std::io::stderr()),
                            Box::new(SystemPause),
                            WAIT_INTERVAL,
                            WAIT_LIMIT,
                        )
                        .map_err(|e| Unavailable(e.to_string()))?,
                    ),
                    Agent::Claude => Box::new(ClaudeCode::new(
                        Box::new(SystemProcesses),
                        "claude".into(),
                        suggested_claude_args(),
                        selection.root.clone(),
                    )),
                };
                let mut evaluator = ManualEvaluator::new(
                    Box::new(DirStore::new(workbook.clone())),
                    runner,
                    Box::new(CheckoutLines::new(selection.root.clone())),
                    Settings {
                        page_size: WORKBOOK_PAGE_SIZE,
                        command: eval_command(workbook),
                        clusters,
                        local_paths: self.local_paths.clone(),
                    },
                );
                if let Some(old_workbook) = reuse_answers {
                    evaluator = evaluator.with_reuse(
                        Box::new(DirStore::new(old_workbook.clone())),
                        Box::new(std::io::stderr()),
                    );
                }
                Ok(Box::new(evaluator))
            }
            EvaluatorChoice::Llm => {
                let Some(api_key) = &self.anthropic_api_key else {
                    return Err(Unavailable(
                        "--evaluator llm needs a Claude API key in ANTHROPIC_API_KEY".into(),
                    ));
                };
                let model = RetryingClient::new(
                    AnthropicClient::new(
                        AnthropicConfig::recommended(api_key.clone()),
                        UreqTransport::new(MODEL_TIMEOUT),
                    ),
                    ThreadPause,
                    MODEL_RETRY_DELAYS.to_vec(),
                );
                Ok(Box::new(LlmEvaluator::new(
                    model,
                    ProjectFiles::new(selection.root.clone(), EXCERPT_LINES),
                    StderrLog,
                    EvaluatorSettings::recommended(clusters),
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests;

fn same_directory(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    matches!(
        (std::fs::canonicalize(a), std::fs::canonicalize(b)),
        (Ok(ca), Ok(cb)) if ca == cb
    )
}
