use super::*;
use crate::commands::{self, Outcome};
use crate::fixture::{self, Scratch};
use crate::store::DirStore;
use crate::workbook::{ByteOffsets, ClusterPlan};
use graph_evaluator::{Decision, ModuleKind, RelationshipKind};
use project_graph::{GraphId, ModuleId};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Plays the agent: runs each command line against the workbook in turn.
struct ScriptedAgent {
    root: PathBuf,
    lines: Vec<Vec<&'static str>>,
    tasks: Rc<RefCell<Vec<AgentTask>>>,
}

impl AgentRunner for ScriptedAgent {
    fn run(&self, task: &AgentTask) -> Result<(), RunError> {
        self.tasks.borrow_mut().push(task.clone());
        let store = DirStore::new(&self.root);
        for line in &self.lines {
            let args: Vec<String> = line.iter().map(|s| s.to_string()).collect();
            let outcome =
                commands::run("sst eval", &args, &store, &mut Vec::new()).map_err(|e| {
                    RunError {
                        message: e.to_string(),
                    }
                })?;
            if outcome == Outcome::Refused {
                return Err(RunError {
                    message: format!("refused: {line:?}"),
                });
            }
        }
        Ok(())
    }
}

struct Failing;

impl AgentRunner for Failing {
    fn run(&self, _task: &AgentTask) -> Result<(), RunError> {
        Err(RunError {
            message: "the agent could not start".into(),
        })
    }
}

fn evaluator(root: &PathBuf, runner: Box<dyn AgentRunner>) -> ManualEvaluator {
    ManualEvaluator::new(
        Box::new(DirStore::new(root)),
        runner,
        Box::new(ByteOffsets),
        Settings {
            page_size: 20,
            command: "sst eval".into(),
            clusters: ClusterPlan::proposed(),
            local_paths: vec![],
        },
    )
}

fn full_session() -> Vec<Vec<&'static str>> {
    vec![
        vec![
            "judge",
            "app",
            "--concern",
            "Composes the program.",
            "--kind",
            "composition",
            "--cluster",
            "Program",
            "--reason",
            "It builds the store and hands it on.",
            "--cite",
            "route:r-wire",
        ],
        vec![
            "judge",
            "disk",
            "--concern",
            "Keeps records in files.",
            "--kind",
            "effect",
            "--cluster",
            "Storage",
            "--reason",
            "It implements the store contract.",
            "--cite",
            "route:r-impl",
        ],
        vec!["defer", "store", "--reason", "Only one item is visible."],
        vec!["clusters", "Program", "Storage"],
        vec![
            "relate",
            "routes/disk+store",
            "--kind",
            "implements",
            "--reason",
            "DiskStore implements Store.",
            "--cite",
            "route:r-impl",
            "--cite",
            "fact:f-impl",
        ],
        vec![
            "relate",
            "routes/app+disk",
            "--kind",
            "full-injection",
            "--reason",
            "app constructs the store.",
            "--cite",
            "route:r-wire",
        ],
        vec![
            "skip-route",
            "route:r-write",
            "--reason",
            "A direct file write; no architecture.",
        ],
        vec!["submit"],
    ]
}

#[test]
fn an_agent_that_works_through_the_workbook_produces_the_evaluation() {
    let scratch = Scratch::new();
    let tasks = Rc::new(RefCell::new(Vec::new()));
    let agent = ScriptedAgent {
        root: scratch.0.clone(),
        lines: full_session(),
        tasks: tasks.clone(),
    };
    let evaluation = evaluator(&scratch.0, Box::new(agent))
        .evaluate(&fixture::graph())
        .unwrap();

    assert_eq!(
        evaluation.set_aside[&project_graph::RouteId("r-write".into())],
        "A direct file write; no architecture."
    );
    assert_eq!(evaluation.graph, GraphId("fixture@1".into()));
    assert!(matches!(
        &evaluation.modules[&ModuleId("disk".into())],
        Decision::Judged { judgment, .. } if judgment.kind == ModuleKind::Effect
    ));
    assert!(matches!(
        &evaluation.modules[&ModuleId("store".into())],
        Decision::Deferred { .. }
    ));
    let kinds: Vec<&RelationshipKind> = evaluation.relationships.iter().map(|r| &r.kind).collect();
    assert_eq!(
        kinds,
        [
            &RelationshipKind::FullInjection,
            &RelationshipKind::Implements
        ]
    );
    let graph = fixture::graph();
    assert!(
        evaluation
            .relationships
            .iter()
            .flat_map(|r| &r.evidence)
            .all(|r| graph.resolve(r).is_some())
    );

    let tasks = tasks.borrow();
    assert_eq!(tasks.len(), 1);
    assert!(
        tasks[0].prompt.contains("INSTRUCTIONS.md") && tasks[0].prompt.contains("sst eval submit")
    );
    assert!(scratch.0.join("INSTRUCTIONS.md").exists());
}

#[test]
fn unsubmitted_answers_are_kept_and_a_later_run_resumes_them_without_the_agent() {
    let scratch = Scratch::new();
    let error = evaluator(&scratch.0, Box::new(ReturnAtOnce))
        .evaluate(&fixture::graph())
        .unwrap_err();
    assert!(error.message.contains("were not submitted"));
    assert!(
        error
            .message
            .contains("finish with `sst eval submit`, then evaluate again")
    );

    // The work happens between runs, as with `sst eval` in a terminal.
    let store = DirStore::new(&scratch.0);
    for line in full_session() {
        let args: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            commands::run("sst eval", &args, &store, &mut Vec::new()).unwrap(),
            Outcome::Done
        );
    }
    let evaluation = evaluator(&scratch.0, Box::new(Failing))
        .evaluate(&fixture::graph())
        .unwrap();
    assert_eq!(evaluation.modules.len(), 3);
}

#[test]
fn a_workbook_for_another_graph_is_never_overwritten() {
    let scratch = Scratch::new();
    let _ = evaluator(&scratch.0, Box::new(ReturnAtOnce)).evaluate(&fixture::graph());
    let mut other = fixture::graph();
    other.id = GraphId("fixture@2".into());
    let error = evaluator(&scratch.0, Box::new(ReturnAtOnce))
        .evaluate(&other)
        .unwrap_err();
    assert!(error.message.contains("belongs to graph fixture@1"));
    assert_eq!(
        DirStore::new(&scratch.0)
            .load_workbook()
            .unwrap()
            .unwrap()
            .graph,
        "fixture@1"
    );
}

#[test]
fn a_runner_failure_is_an_evaluation_error() {
    let scratch = Scratch::new();
    let error = evaluator(&scratch.0, Box::new(Failing))
        .evaluate(&fixture::graph())
        .unwrap_err();
    assert_eq!(
        error.message,
        "the evaluation run failed: the agent could not start"
    );
}

#[test]
fn submitted_answers_that_were_changed_by_hand_are_checked_again() {
    let scratch = Scratch::new();
    let agent = ScriptedAgent {
        root: scratch.0.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&scratch.0, Box::new(agent))
        .evaluate(&fixture::graph())
        .unwrap();
    let path = scratch.0.join("answers/clusters.json");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\"Storage\"", "\"Disks\"");
    std::fs::write(&path, text).unwrap();
    let error = evaluator(&scratch.0, Box::new(Failing))
        .evaluate(&fixture::graph())
        .unwrap_err();
    assert!(
        error.message.contains("have problems") && error.message.contains("cluster \"Storage\"")
    );
}

#[test]
fn with_fixed_clusters_the_agent_records_no_list_and_the_evaluation_keeps_the_fixed_order() {
    let scratch = Scratch::new();
    let lines: Vec<Vec<&'static str>> = full_session()
        .into_iter()
        .filter(|line| line[0] != "clusters")
        .collect();
    let agent = ScriptedAgent {
        root: scratch.0.clone(),
        lines,
        tasks: Rc::default(),
    };
    let fixed = vec![
        "Program".to_string(),
        "Storage".to_string(),
        "Base".to_string(),
    ];
    let evaluator = ManualEvaluator::new(
        Box::new(DirStore::new(&scratch.0)),
        Box::new(agent),
        Box::new(ByteOffsets),
        Settings {
            page_size: 20,
            command: "sst eval".into(),
            clusters: ClusterPlan::fixed(fixed.clone(), Default::default()).unwrap(),
            local_paths: vec![],
        },
    );
    let evaluation = evaluator.evaluate(&fixture::graph()).unwrap();
    let order: Vec<&str> = evaluation.clusters.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(order, ["Program", "Storage", "Base"]);

    let store = DirStore::new(&scratch.0);
    assert_eq!(
        store.load_workbook().unwrap().unwrap().fixed_clusters,
        Some(fixed)
    );
    let instructions = std::fs::read_to_string(scratch.0.join("INSTRUCTIONS.md")).unwrap();
    assert!(
        instructions
            .contains("The clusters are fixed, from top to bottom: Program, Storage, Base.")
    );
    let args = vec!["clusters".to_string(), "Other".to_string()];
    let mut out = Vec::new();
    assert_eq!(
        commands::run("sst eval", &args, &store, &mut out).unwrap(),
        Outcome::Refused
    );
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("the cluster list is fixed")
    );
}

fn evaluator_with(root: &PathBuf, clusters: ClusterPlan) -> ManualEvaluator {
    ManualEvaluator::new(
        Box::new(DirStore::new(root)),
        Box::new(ReturnAtOnce),
        Box::new(ByteOffsets),
        Settings {
            page_size: 20,
            command: "sst eval".into(),
            clusters,
            local_paths: vec![],
        },
    )
}

fn fixed(names: &[&str]) -> ClusterPlan {
    ClusterPlan::fixed(
        names.iter().map(|n| n.to_string()).collect(),
        Default::default(),
    )
    .unwrap()
}

#[test]
fn a_workbook_made_with_another_layer_plan_is_refused_and_kept() {
    for (first, second) in [
        (ClusterPlan::proposed(), fixed(&["Program", "Storage"])),
        (fixed(&["Program", "Storage"]), ClusterPlan::proposed()),
        (
            fixed(&["Program", "Storage"]),
            fixed(&["Storage", "Program"]),
        ),
    ] {
        let scratch = Scratch::new();
        let _ = evaluator_with(&scratch.0, first.clone()).evaluate(&fixture::graph());
        let error = evaluator_with(&scratch.0, second)
            .evaluate(&fixture::graph())
            .unwrap_err();
        assert!(
            error.message.starts_with("the layer plan changed"),
            "{}",
            error.message
        );
        assert!(error.message.contains("start a fresh workbook"));
        let kept = DirStore::new(&scratch.0).load_workbook().unwrap().unwrap();
        let first_names = first
            .fixed_clusters()
            .map(|c| c.iter().map(|n| n.0.clone()).collect::<Vec<_>>());
        assert_eq!(kept.fixed_clusters, first_names);
    }
}

#[test]
fn the_same_layer_plan_resumes_the_workbook() {
    let scratch = Scratch::new();
    let plan = fixed(&["Program", "Storage"]);
    let _ = evaluator_with(&scratch.0, plan.clone()).evaluate(&fixture::graph());
    let error = evaluator_with(&scratch.0, plan)
        .evaluate(&fixture::graph())
        .unwrap_err();
    assert!(
        error.message.contains("were not submitted"),
        "{}",
        error.message
    );
}

#[test]
fn manual_evaluator_refuses_submitted_answers_with_local_paths() {
    let scratch = Scratch::new();
    let agent = ScriptedAgent {
        root: scratch.0.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&scratch.0, Box::new(agent))
        .evaluate(&fixture::graph())
        .unwrap();

    // Hand-edit a submitted answer to include the user's home directory.
    let path = scratch.0.join("answers/module_2fstore.json");
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("Only one item is visible.", "See /srv/custom-home/notes.");
    std::fs::write(&path, text).unwrap();

    let eval = ManualEvaluator::new(
        Box::new(DirStore::new(&scratch.0)),
        Box::new(Failing),
        Box::new(ByteOffsets),
        Settings {
            page_size: 20,
            command: "sst eval".into(),
            clusters: ClusterPlan::proposed(),
            local_paths: vec!["/srv/custom-home".into()],
        },
    );
    let error = eval.evaluate(&fixture::graph()).unwrap_err();
    assert!(
        error.message.contains("have problems") && error.message.contains("/srv/custom-home"),
        "{}",
        error.message
    );
}

/// Shared in-memory buffer for capturing reuse reports from `ManualEvaluator`.
#[derive(Clone, Default)]
struct Capture(Rc<RefCell<Vec<u8>>>);

impl Capture {
    fn text(&self) -> String {
        String::from_utf8(self.0.borrow().clone()).unwrap()
    }
}

impl std::io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Recursively snapshots every file's relative path and bytes under `root` to
/// prove an old workbook directory is never modified.
fn snapshot_dir(root: &std::path::Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn walk(
        base: &std::path::Path,
        dir: &std::path::Path,
        out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
    ) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).unwrap().to_path_buf();
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn reuse_same_graph_at_a_different_commit_reuses_everything_with_no_agent_run() {
    let old_scratch = Scratch::new();
    let old_agent = ScriptedAgent {
        root: old_scratch.0.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&old_scratch.0, Box::new(old_agent))
        .evaluate(&fixture::graph())
        .unwrap();
    let old_snapshot = snapshot_dir(&old_scratch.0);

    // Same graph structure at a different commit / graph ID.
    let mut new_graph = fixture::graph();
    new_graph.id = GraphId("fixture@2".into());
    new_graph.build.source_revision = "commit-2".into();

    let new_scratch = Scratch::new();
    let report = Capture::default();
    // `Failing` would error if the agent were ever invoked.
    let evaluation = evaluator(&new_scratch.0, Box::new(Failing))
        .with_reuse(
            Box::new(DirStore::new(&old_scratch.0)),
            Box::new(report.clone()),
        )
        .evaluate(&new_graph)
        .unwrap();

    assert_eq!(evaluation.graph, GraphId("fixture@2".into()));
    assert_eq!(evaluation.modules.len(), 3);
    assert_eq!(evaluation.relationships.len(), 2);
    assert_eq!(evaluation.set_aside.len(), 1);
    let report_text = report.text();
    assert!(
        report_text.contains("7 copied, 0 dropped")
            && report_text.contains("All answers reused; no agent run needed."),
        "{report_text}"
    );
    // The old workbook directory is strictly read-only.
    assert_eq!(snapshot_dir(&old_scratch.0), old_snapshot);
}

#[test]
fn reuse_on_changed_graph_drops_stale_answers_and_leaves_the_rest_for_the_agent() {
    let old_scratch = Scratch::new();
    let old_agent = ScriptedAgent {
        root: old_scratch.0.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&old_scratch.0, Box::new(old_agent))
        .evaluate(&fixture::graph())
        .unwrap();
    let old_snapshot = snapshot_dir(&old_scratch.0);

    // Changed graph: `r-write` and `r-wire` are gone.
    let mut new_graph = fixture::graph();
    new_graph.id = GraphId("fixture@2".into());
    new_graph
        .routes
        .remove(&project_graph::RouteId("r-write".into()));
    new_graph
        .routes
        .remove(&project_graph::RouteId("r-wire".into()));

    let new_scratch = Scratch::new();
    let report = Capture::default();
    let error = evaluator(&new_scratch.0, Box::new(ReturnAtOnce))
        .with_reuse(
            Box::new(DirStore::new(&old_scratch.0)),
            Box::new(report.clone()),
        )
        .evaluate(&new_graph)
        .unwrap_err();
    assert!(
        error.message.contains("were not submitted"),
        "{}",
        error.message
    );

    let report_text = report.text();
    assert!(report_text.contains("4 copied, 3 dropped"), "{report_text}");
    assert!(
        report_text.contains("Dropped module:app:")
            && report_text.contains("Dropped relationship routes/app+disk#1:")
            && report_text.contains("Dropped route:r-write as set aside:"),
        "{report_text}"
    );

    // Valid answers were saved in the new workbook; stale ones were left unanswered.
    let new_store = DirStore::new(&new_scratch.0);
    let carried = new_store.load_answers().unwrap();
    assert!(carried.contains_key(&crate::workbook::PieceId::clusters()));
    assert!(carried.contains_key(&crate::workbook::PieceId::module("disk")));
    assert!(carried.contains_key(&crate::workbook::PieceId::module("store")));
    assert!(!carried.contains_key(&crate::workbook::PieceId::module("app")));
    assert!(!new_store.submitted().unwrap());
    assert_eq!(snapshot_dir(&old_scratch.0), old_snapshot);

    // Answer the remaining module (`app`), submit, and resume even with `--reuse-answers`
    // still passed: resuming keeps the new answer rather than overwriting it.
    for line in [
        vec![
            "defer",
            "app",
            "--reason",
            "No routes remain for app after refactor.",
        ],
        vec!["submit"],
    ] {
        let args: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            commands::run("sst eval", &args, &new_store, &mut Vec::new()).unwrap(),
            Outcome::Done
        );
    }
    let resume_report = Capture::default();
    let evaluation = evaluator(&new_scratch.0, Box::new(Failing))
        .with_reuse(
            Box::new(DirStore::new(&old_scratch.0)),
            Box::new(resume_report.clone()),
        )
        .evaluate(&new_graph)
        .unwrap();
    assert!(matches!(
        &evaluation.modules[&ModuleId("app".into())],
        Decision::Deferred { reason } if reason.contains("refactor")
    ));
    assert!(
        resume_report.text().contains("Resuming existing workbook"),
        "{}",
        resume_report.text()
    );
    assert_eq!(snapshot_dir(&old_scratch.0), old_snapshot);
}

#[test]
fn reuse_drops_old_answers_that_now_fail_checks_including_local_paths() {
    let old_scratch = Scratch::new();
    let old_agent = ScriptedAgent {
        root: old_scratch.0.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&old_scratch.0, Box::new(old_agent))
        .evaluate(&fixture::graph())
        .unwrap();

    // Pollute an answer in the old workbook with an expanded `$PATH` (as from
    // before #87).
    let polluted_path = old_scratch.0.join("answers/module_2fstore.json");
    let polluted = std::fs::read_to_string(&polluted_path).unwrap().replace(
        "Only one item is visible.",
        "Reads /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin.",
    );
    std::fs::write(&polluted_path, polluted).unwrap();
    let old_snapshot = snapshot_dir(&old_scratch.0);

    let mut new_graph = fixture::graph();
    new_graph.id = GraphId("fixture@2".into());
    let new_scratch = Scratch::new();
    let report = Capture::default();
    let error = evaluator(&new_scratch.0, Box::new(ReturnAtOnce))
        .with_reuse(
            Box::new(DirStore::new(&old_scratch.0)),
            Box::new(report.clone()),
        )
        .evaluate(&new_graph)
        .unwrap_err();
    assert!(
        error.message.contains("were not submitted"),
        "{}",
        error.message
    );
    let report_text = report.text();
    assert!(report_text.contains("6 copied, 1 dropped"), "{report_text}");
    assert!(
        report_text.contains("Dropped module:store:")
            && report_text.contains("expanded environment variable"),
        "{report_text}"
    );
    let new_store = DirStore::new(&new_scratch.0);
    let carried = new_store.load_answers().unwrap();
    assert!(!carried.contains_key(&crate::workbook::PieceId::module("store")));
    assert!(carried.contains_key(&crate::workbook::PieceId::module("disk")));
    assert!(!new_store.submitted().unwrap());
    assert_eq!(snapshot_dir(&old_scratch.0), old_snapshot);
}

#[test]
fn reuse_does_not_auto_submit_when_a_surviving_handle_changes_target() {
    let old_scratch = Scratch::new();
    let old_agent = ScriptedAgent {
        root: old_scratch.0.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&old_scratch.0, Box::new(old_agent))
        .evaluate(&fixture::graph())
        .unwrap();
    let old_snapshot = snapshot_dir(&old_scratch.0);

    // Same handles (`fact:f-write`, `route:r-write`), different external target.
    let mut new_graph = fixture::graph();
    new_graph.id = GraphId("fixture@2".into());
    new_graph
        .facts
        .get_mut(&project_graph::FactId("f-write".into()))
        .unwrap()
        .object = project_graph::Endpoint::External("std::process::exit".into());
    new_graph
        .routes
        .get_mut(&project_graph::RouteId("r-write".into()))
        .unwrap()
        .origin = project_graph::Endpoint::External("std::process::exit".into());

    let new_scratch = Scratch::new();
    let report = Capture::default();
    let error = evaluator(&new_scratch.0, Box::new(ReturnAtOnce))
        .with_reuse(
            Box::new(DirStore::new(&old_scratch.0)),
            Box::new(report.clone()),
        )
        .evaluate(&new_graph)
        .unwrap_err();
    assert!(
        error.message.contains("were not submitted"),
        "{}",
        error.message
    );
    let report_text = report.text();
    assert!(report_text.contains("6 copied, 1 dropped"), "{report_text}");
    assert!(
        report_text
            .contains("Dropped route:r-write as set aside: route:r-write changed in the new graph"),
        "{report_text}"
    );
    assert_eq!(snapshot_dir(&old_scratch.0), old_snapshot);
}

#[test]
fn reuse_rejects_overlapping_destination_and_keeps_source_workbook_unchanged() {
    let container = Scratch::new();
    let old_dir = container.0.join("old-wb");
    let old_agent = ScriptedAgent {
        root: old_dir.clone(),
        lines: full_session(),
        tasks: Rc::default(),
    };
    evaluator(&old_dir, Box::new(old_agent))
        .evaluate(&fixture::graph())
        .unwrap();
    let old_snapshot = snapshot_dir(&old_dir);
    let old_answers_before = DirStore::new(&old_dir).load_answers().unwrap();

    let mut new_graph = fixture::graph();
    new_graph.id = GraphId("fixture@2".into());

    let mut overlapping_destinations = vec![
        old_dir.clone(),
        old_dir.join("answers"),
        old_dir.join("nested/sub"),
        container.0.clone(),
    ];
    #[cfg(unix)]
    {
        let link = container.0.join("link-to-old");
        std::os::unix::fs::symlink(&old_dir, &link).unwrap();
        overlapping_destinations.push(link.join("answers"));
        overlapping_destinations.push(link.join("missing/../answers"));
    }

    for dest in overlapping_destinations {
        let error = evaluator(&dest, Box::new(Failing))
            .with_reuse(
                Box::new(DirStore::new(&old_dir)),
                Box::new(Capture::default()),
            )
            .evaluate(&new_graph)
            .unwrap_err();
        assert!(
            error.message.contains("must not overlap"),
            "dest {}: {}",
            dest.display(),
            error.message
        );
        // The read-only source workbook stays byte-for-byte intact and readable.
        assert_eq!(snapshot_dir(&old_dir), old_snapshot);
        assert_eq!(
            DirStore::new(&old_dir).load_answers().unwrap(),
            old_answers_before
        );
    }
}
