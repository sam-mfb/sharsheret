//! Running `sst draft`: load a draft and its base map, lay the draft over
//! the base, and check it, write its page, or preview it live. Each also
//! gives the draft's layer warnings: dependencies the draft makes point up
//! the layers, and how many the base map already has. They never fail a
//! command. The work is
//! done by map-persist, map-draft, map-web and map-preview; this module
//! composes them. Files, the preview and the watcher are injected.

use map_draft::{BaseMismatch, DraftProblem, LayerWarnings};
use map_persist::{LoadError, MapDocument};
use project_map::{Draft, DraftBase, MapPart, MapProblem, ProjectMap};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// What `sst draft` should do with a draft file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftCommand {
    /// Report the draft's problems; fail if there are any.
    Check { draft: PathBuf },
    /// Write the draft's page to `out`; fail if the draft has problems.
    Render { draft: PathBuf, out: PathBuf },
    /// Serve a live preview at `listen`, rebuilt whenever the draft or its
    /// base changes, until stopped.
    Preview {
        draft: PathBuf,
        listen: std::net::SocketAddr,
    },
}

/// The files `sst draft` reads and writes, and what it tells the person
/// running it.
pub trait DraftFiles {
    fn read(&self, path: &Path) -> std::io::Result<String>;
    /// Writes `text` to the file at `path`, creating any missing parent
    /// folders and replacing what was there.
    fn write(&mut self, path: &Path, text: &str) -> std::io::Result<()>;
    fn note(&mut self, message: &str);
}

/// Where a preview shows each build.
pub trait PreviewSink {
    fn show_page(&self, page: String);
    fn show_problems(&self, problems: Vec<String>);
}

/// Watches a set of files.
pub trait WatchFiles {
    /// Watches `paths` from now on: what they hold now is the baseline, and
    /// only a later change counts.
    fn watch(&mut self, paths: &[PathBuf]) -> Result<(), String>;
    /// Waits until any watched file changes from its baseline, which then
    /// becomes the new baseline.
    fn wait(&mut self) -> Result<(), String>;
}

#[derive(Debug, Error)]
pub enum DraftError {
    #[error("the draft has {0} problem(s)")]
    Problems(usize),
    #[error("writing {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("watching the draft failed: {0}")]
    Watch(String),
}

/// One attempt to build a draft's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    /// The page, or every problem found, each as a line to show.
    pub page: Result<String, Vec<String>>,
    /// The draft's layer warnings, each as a line to show, whether or not
    /// it has problems. The page lists them too.
    pub warnings: Vec<String>,
    /// The files the build read or tried to read: the draft, and its base
    /// once the draft names one.
    pub sources: Vec<PathBuf>,
}

/// Loads the draft at `path` and its base, lays the draft over the base, and
/// builds the page. A base path is relative to the draft's folder.
pub fn build(path: &Path, files: &dyn DraftFiles) -> Build {
    let mut sources = vec![path.to_path_buf()];
    let laid = lay_over(path, files, &mut sources);
    let page = laid
        .map
        .map(|map| map_web::page_with_warnings(&map, &laid.warnings));
    Build {
        page,
        warnings: laid.warnings,
        sources,
    }
}

/// Loads the draft at `path` and its base, and lays the draft over the base.
/// Returns the combined map, or every problem found, each as a line to show.
pub fn laid_over(path: &Path, files: &dyn DraftFiles) -> Result<ProjectMap, Vec<String>> {
    lay_over(path, files, &mut vec![]).map
}

/// A draft laid over its base.
struct Laid {
    /// The combined map, or every problem found, each as a line to show.
    map: Result<ProjectMap, Vec<String>>,
    /// The layer warnings, once the draft and its base are read.
    warnings: Vec<String>,
}

impl Laid {
    fn failed(problems: Vec<String>) -> Self {
        Laid {
            map: Err(problems),
            warnings: vec![],
        }
    }
}

/// As `laid_over`, with the layer warnings, adding each file it reads or
/// tries to read to `sources`.
fn lay_over(path: &Path, files: &dyn DraftFiles, sources: &mut Vec<PathBuf>) -> Laid {
    let draft = match load_draft(path, files) {
        Ok(draft) => draft,
        Err(problems) => return Laid::failed(problems),
    };
    let base = match &draft.base {
        DraftBase::Saved(base) => {
            let base_path = path.parent().unwrap_or(Path::new("")).join(base);
            sources.push(base_path.clone());
            match load_map(&base_path, files) {
                Ok(map) => Some(map),
                Err(problems) => return Laid::failed(problems),
            }
        }
        DraftBase::None { .. } => None,
    };
    let combined = match map_draft::combine(&draft, base.as_ref()) {
        Ok(combined) => combined,
        Err(mismatch) => {
            return Laid::failed(vec![format!(
                "{}: {}",
                path.display(),
                describe_mismatch(&mismatch)
            )]);
        }
    };
    let warnings = describe_layer_warnings(
        &map_draft::layer_warnings(&combined.map, base.as_ref()),
        base.is_some(),
    );
    let map = if combined.problems.is_empty() {
        Ok(combined.map)
    } else {
        Err(combined
            .problems
            .iter()
            .map(|problem| format!("{}: {}", path.display(), describe(problem)))
            .collect())
    };
    Laid { map, warnings }
}

/// The layer warnings in words: one line for each dependency the draft
/// makes point up the layers, then, over a base, how many the base has.
pub fn describe_layer_warnings(warnings: &LayerWarnings, over_base: bool) -> Vec<String> {
    let mut lines: Vec<String> = warnings
        .draft
        .iter()
        .map(|upward| {
            format!(
                "warning: module {} in layer {} uses module {} in layer {}, which is listed above it; layers run from top to bottom, so a module's layer should sit at or above every layer it uses",
                upward.dependency.from.0, upward.from_layer.0, upward.dependency.to.0, upward.to_layer.0
            )
        })
        .collect();
    if over_base {
        lines.push(match warnings.base {
            1 => "the base map already has 1 dependency that points up the layers".into(),
            count => {
                format!("the base map already has {count} dependencies that point up the layers")
            }
        });
    }
    lines
}

/// `sst draft check`: reports each layer warning and each problem, and
/// fails if there are problems. Warnings alone do not fail it. When modules
/// span more than one repository, lists each repository and its modules.
pub fn check(draft: &Path, files: &mut dyn DraftFiles) -> Result<(), DraftError> {
    let laid = lay_over(draft, files, &mut vec![]);
    note_warnings(draft, files, &laid.warnings);
    match laid.map {
        Ok(map) => {
            files.note(&format!("{}: no problems", draft.display()));
            for line in repository_notes(&map) {
                files.note(&line);
            }
            Ok(())
        }
        Err(problems) => report(files, problems),
    }
}

/// `sst draft render`: writes the page to `out`, or reports each problem and
/// fails. It reports the layer warnings either way; the page lists them too.
pub fn render(draft: &Path, out: &Path, files: &mut dyn DraftFiles) -> Result<(), DraftError> {
    let laid = lay_over(draft, files, &mut vec![]);
    note_warnings(draft, files, &laid.warnings);
    match laid.map {
        Ok(map) => {
            let page = map_web::page_with_warnings(&map, &laid.warnings);
            files
                .write(out, &page)
                .map_err(|source| DraftError::Write {
                    path: out.to_path_buf(),
                    source,
                })?;
            files.note(&format!("wrote the draft's page to {}", out.display()));
            for line in repository_notes(&map) {
                files.note(&line);
            }
            Ok(())
        }
        Err(problems) => report(files, problems),
    }
}

fn note_warnings(draft: &Path, files: &mut dyn DraftFiles, warnings: &[String]) {
    for warning in warnings {
        files.note(&format!("{}: {warning}", draft.display()));
    }
}

/// One note per repository when any module belongs to another repository than
/// the map's own project, listing the map's own project first and then other
/// repositories in sorted order.
fn repository_notes(map: &ProjectMap) -> Vec<String> {
    let mut own = Vec::new();
    let mut others: std::collections::BTreeMap<&str, Vec<&str>> = std::collections::BTreeMap::new();
    for (id, module) in &map.modules {
        match module.repository.as_deref() {
            Some(repo) if repo != map.project => {
                others.entry(repo).or_default().push(id.0.as_str());
            }
            Some(_) | None => own.push(id.0.as_str()),
        }
    }
    if others.is_empty() {
        return Vec::new();
    }
    let format_group = |repo: &str, modules: &[&str]| {
        let word = if modules.len() == 1 {
            "module"
        } else {
            "modules"
        };
        format!(
            "repository {repo} ({} {word}): {}",
            modules.len(),
            modules.join(", ")
        )
    };
    let mut notes = Vec::new();
    if !own.is_empty() {
        notes.push(format_group(&map.project, &own));
    }
    for (repo, modules) in others {
        notes.push(format_group(repo, &modules));
    }
    notes
}

/// `sst draft preview`: builds the draft and shows the result, then waits
/// for its files to change and does it again. Returns only when watching
/// fails.
///
/// Each build reads files that are already watched, so an edit made while
/// they are read is noticed. A build that reads a new set of files, such as
/// when the draft names another base, watches the new set and builds again
/// before showing anything.
pub fn preview(
    draft: &Path,
    files: &dyn DraftFiles,
    sink: &dyn PreviewSink,
    watch: &mut dyn WatchFiles,
) -> DraftError {
    let mut watched = vec![draft.to_path_buf()];
    if let Err(error) = watch.watch(&watched) {
        return DraftError::Watch(error);
    }
    loop {
        let built = build(draft, files);
        if built.sources != watched {
            watched = built.sources;
            if let Err(error) = watch.watch(&watched) {
                return DraftError::Watch(error);
            }
            continue;
        }
        match built.page {
            Ok(page) => sink.show_page(page),
            Err(problems) => sink.show_problems(problems),
        }
        if let Err(error) = watch.wait() {
            return DraftError::Watch(error);
        }
    }
}

fn report(files: &mut dyn DraftFiles, problems: Vec<String>) -> Result<(), DraftError> {
    for problem in &problems {
        files.note(problem);
    }
    Err(DraftError::Problems(problems.len()))
}

fn load_draft(path: &Path, files: &dyn DraftFiles) -> Result<Draft, Vec<String>> {
    match load(path, files)? {
        MapDocument::Draft(draft) => Ok(draft),
        MapDocument::Map(_) => Err(vec![format!(
            "{}: is a saved map, not a draft",
            path.display()
        )]),
    }
}

fn load_map(path: &Path, files: &dyn DraftFiles) -> Result<ProjectMap, Vec<String>> {
    match load(path, files)? {
        MapDocument::Map(map) => Ok(map),
        MapDocument::Draft(_) => Err(vec![format!(
            "{}: is a draft, but a draft's base must be a saved map",
            path.display()
        )]),
    }
}

fn load(path: &Path, files: &dyn DraftFiles) -> Result<MapDocument, Vec<String>> {
    let text = files
        .read(path)
        .map_err(|error| vec![format!("{}: {error}", path.display())])?;
    map_persist::load(&text).map_err(|error| vec![located(path, &error)])
}

/// `path:line:column: message`, or `path: message` without a position.
fn located(path: &Path, error: &LoadError) -> String {
    match error.position {
        Some(position) => format!(
            "{}:{}:{}: {}",
            path.display(),
            position.line,
            position.column,
            error.message
        ),
        None => format!("{}: {}", path.display(), error.message),
    }
}

fn describe_mismatch(mismatch: &BaseMismatch) -> String {
    mismatch.to_string()
}

fn part(part: &MapPart) -> String {
    match part {
        MapPart::Module(id) => format!("module {}", id.0),
        MapPart::Dependency(id) => format!("the dependency of {} on {}", id.from.0, id.to.0),
        MapPart::Route(id) => format!("route {}", id.0),
    }
}

/// A draft problem in words.
pub fn describe(problem: &DraftProblem) -> String {
    match problem {
        DraftProblem::Collision { part: p } => {
            format!(
                "{} is already in the base map; add it under another key",
                part(p)
            )
        }
        DraftProblem::EvidenceCollision { citation } => {
            format!("evidence {} is already in the base map", citation.0)
        }
        DraftProblem::LayerCollision { layer } => {
            format!("layer {} is already listed by the base map", layer.0)
        }
        DraftProblem::UpdateOfMissingPart { part: p } => {
            format!("updates {}, which the base map does not have", part(p))
        }
        DraftProblem::RemovalOfMissingPart { part: p } => {
            format!("removes {}, which the base map does not have", part(p))
        }
        DraftProblem::ChangeOfProposal { part: p } => format!(
            "changes {}, which the base map already marks as a proposal",
            part(p)
        ),
        DraftProblem::IncompleteUpdate { part: p, missing } => format!(
            "updates {}, which the base map has not judged, without {}",
            part(p),
            missing.join(" or ")
        ),
        DraftProblem::UpdatedAndRemoved { part: p } => {
            format!("both updates and removes {}", part(p))
        }
        DraftProblem::Map(problem) => describe_map(problem),
    }
}

/// One line describing a problem `ProjectMap::problems` found.
pub fn describe_map(problem: &MapProblem) -> String {
    match problem {
        MapProblem::MissingEvidence { part: p, citation } => {
            format!(
                "{} cites {}, which is not in the evidence",
                part(p),
                citation.0
            )
        }
        MapProblem::MissingModule { part: p, module } => {
            format!(
                "{} names module {}, which is not on the map",
                part(p),
                module.0
            )
        }
        MapProblem::MissingDependency {
            route,
            hop,
            dependency,
        } => format!(
            "route {} hop {} travels along the dependency of {} on {}, which is not on the map",
            route.0,
            hop + 1,
            dependency.from.0,
            dependency.to.0
        ),
        MapProblem::ObservedRestsOnAddition { part: p, addition } => format!(
            "{} is in code but rests on {}, which is a proposed addition",
            part(p),
            part(addition)
        ),
        MapProblem::ObservedCitesProposal { part: p, citation } => format!(
            "{} is in code but cites the proposal note {}",
            part(p),
            citation.0
        ),
        MapProblem::HopStatusMismatch { route, hop } => format!(
            "route {} hop {}: an added route's hops are proposed, and a route in code has none",
            route.0,
            hop + 1
        ),
        MapProblem::ProposedRestsOnRemoval { part: p, removed } => format!(
            "{} is proposed but rests on {}, which is proposed for removal",
            part(p),
            part(removed)
        ),
        MapProblem::UpdateChangesNothing { part: p } => {
            format!(
                "the update of {} reaches the same judgment as the review in code",
                part(p)
            )
        }
        MapProblem::UnlistedLayer { module, layer } => {
            format!(
                "module {} is in layer {}, which the map does not list",
                module.0, layer.0
            )
        }
    }
}

#[cfg(test)]
mod tests;
