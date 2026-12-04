//! The commands an agent or a person uses to read a workbook and record
//! answers. A program mounts them under a name of its own, such as
//! `sst eval`, and passes the remaining arguments to [`run`].

mod args;

use crate::answers::{self, Edit, ModuleAnswer};
use crate::checking::{self, Finding, Progress};
use crate::store::{StoreError, WorkbookStore};
use crate::workbook::{PieceId, PieceSubject, Workbook};
use args::Args;
use std::io::{Read, Write};

/// How a command ended, other than by failing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// An answer was refused, or a check found problems. The output says why.
    Refused,
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("{0}\nRun `help` for the list of commands.")]
    Usage(String),
    #[error("there is no workbook at {0}")]
    NoWorkbook(String),
    #[error("{0}")]
    Input(String),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("could not write the output: {0}")]
    Output(#[from] std::io::Error),
}

/// Runs one command with empty standard input and no extra local paths.
/// `command` is how the reader invokes these commands, for help text, such as
/// `sst eval`.
pub fn run(
    command: &str,
    arguments: &[String],
    store: &dyn WorkbookStore,
    out: &mut dyn Write,
) -> Result<Outcome, CommandError> {
    run_with_io(command, arguments, store, &mut std::io::empty(), out, &[])
}

/// Runs one command, reading `-` text flags from `input` and also refusing any
/// local paths in `local_paths` (such as the user's home directory) in
/// addition to the workbook's own folder.
pub fn run_with_io(
    command: &str,
    arguments: &[String],
    store: &dyn WorkbookStore,
    input: &mut dyn Read,
    out: &mut dyn Write,
    local_paths: &[String],
) -> Result<Outcome, CommandError> {
    let mut args = Args::new(arguments);
    let Some(name) = args.next_positional() else {
        writeln!(out, "{}", help(command))?;
        return Ok(Outcome::Done);
    };
    if name == "help" {
        writeln!(out, "{}", help(command))?;
        return Ok(Outcome::Done);
    }
    let workbook = store
        .load_workbook()?
        .ok_or_else(|| CommandError::NoWorkbook(store.location()))?;
    let answers = store.load_answers()?;
    let effective_paths = effective_local_paths(&store.location(), local_paths);
    let edit = match name.as_str() {
        "index" => return index(&workbook, &answers, &mut args, out),
        "show" => return show(&workbook, &answers, &mut args, out),
        "check" => return check(&workbook, &answers, &mut args, &effective_paths, out),
        "submit" => return submit(&workbook, &answers, &mut args, store, &effective_paths, out),
        "judge" => {
            let module = args.required_positional("a module")?;
            let concern = required_text_source(&mut args, "--concern", "--concern-file")?;
            let kind = args.required("--kind")?;
            let cluster = args.required("--cluster")?;
            let reason = required_text_source(&mut args, "--reason", "--reason-file")?;
            let cite = args.all("--cite");
            if concern.is_stdin() && reason.is_stdin() {
                return Err(CommandError::Usage(
                    "cannot read both --concern-file and --reason-file from standard input (-)"
                        .into(),
                ));
            }
            args.finish()?;
            Edit::Judge {
                module,
                concern: concern.read(input)?,
                kind,
                cluster,
                reason: reason.read(input)?,
                cite,
            }
        }
        "defer" => {
            let module = args.required_positional("a module")?;
            let reason = required_text_source(&mut args, "--reason", "--reason-file")?;
            args.finish()?;
            Edit::Defer {
                module,
                reason: reason.read(input)?,
            }
        }
        "clusters" => {
            let names = args.rest_positional();
            args.finish()?;
            Edit::Clusters(names)
        }
        "relate" => {
            let piece = PieceId(args.required_positional("a routes piece")?);
            let kind = args.required("--kind")?;
            let reason = required_text_source(&mut args, "--reason", "--reason-file")?;
            let cite = args.all("--cite");
            args.finish()?;
            Edit::Relate {
                piece,
                kind,
                reason: reason.read(input)?,
                cite,
            }
        }
        "withdraw" => {
            let relationship = args.required_positional("a relationship identifier")?;
            args.finish()?;
            Edit::Withdraw { relationship }
        }
        "skip-route" => {
            let route = args.required_positional("a route handle")?;
            let reason = required_text_source(&mut args, "--reason", "--reason-file")?;
            args.finish()?;
            Edit::SetAside {
                route,
                reason: reason.read(input)?,
            }
        }
        "skip-rest" => {
            let piece = PieceId(args.required_positional("a routes piece")?);
            let reason = required_text_source(&mut args, "--reason", "--reason-file")?;
            args.finish()?;
            Edit::SetAsideRest {
                piece,
                reason: reason.read(input)?,
            }
        }
        "reopen" => {
            let target = args.required_positional("a route handle or routes piece")?;
            let reason = optional_text_source(&mut args, "--reason", "--reason-file")?;
            let is_piece = workbook.piece(&PieceId(target.clone())).is_some();
            if !is_piece
                && (target.starts_with("route:") || workbook.route_handle(&target).is_some())
            {
                if reason.is_some() {
                    return Err(CommandError::Usage(
                        "give --reason or --reason-file with a routes piece, not a route handle"
                            .into(),
                    ));
                }
                args.finish()?;
                Edit::ReopenRoute { route: target }
            } else {
                args.finish()?;
                let reason = match reason {
                    Some(source) => Some(source.read(input)?),
                    None => None,
                };
                Edit::ReopenPiece {
                    piece: PieceId(target),
                    reason,
                }
            }
        }
        other => return Err(CommandError::Usage(format!("unknown command {other:?}"))),
    };
    match answers::record_with_local_paths(&workbook, &answers, edit, &effective_paths) {
        Ok(recorded) => {
            store.save_answers(&recorded.piece, &recorded.answers[&recorded.piece])?;
            store.set_submitted(false)?;
            writeln!(out, "Recorded {}.", subject_text(&recorded.subject))?;
            match &recorded.subject {
                checking::Subject::Piece(piece) => {
                    let before = answers.get(piece).map_or(0, |a| a.set_aside.len());
                    let after = recorded.answers[piece].set_aside.len();
                    writeln!(out, "{} routes set aside.", after - before)?;
                }
                checking::Subject::ReopenedPiece(piece) => {
                    let before = answers.get(piece).map_or(0, |a| a.set_aside.len());
                    let after = recorded.answers[piece].set_aside.len();
                    let count = before - after;
                    let word = if count == 1 { "route" } else { "routes" };
                    writeln!(out, "{count} {word} reopened.")?;
                }
                _ => {}
            }
            print_findings(out, "Warning", &recorded.warnings)?;
            Ok(Outcome::Done)
        }
        Err(refused) => {
            writeln!(out, "Not recorded:")?;
            print_findings(out, "Problem", &refused.problems)?;
            Ok(Outcome::Refused)
        }
    }
}

/// Where a free-text flag's value comes from: directly on the command line or
/// from a file / standard input (`-`).
enum TextSource {
    Inline(String),
    File(String),
}

impl TextSource {
    fn is_stdin(&self) -> bool {
        matches!(self, TextSource::File(path) if path == "-")
    }

    fn read(self, input: &mut dyn Read) -> Result<String, CommandError> {
        match self {
            TextSource::Inline(text) => Ok(text),
            TextSource::File(path) if path == "-" => {
                let mut text = String::new();
                input.read_to_string(&mut text).map_err(|error| {
                    CommandError::Input(format!("could not read standard input: {error}"))
                })?;
                Ok(text.trim_end_matches(['\r', '\n']).to_string())
            }
            TextSource::File(path) => {
                let text = std::fs::read_to_string(&path).map_err(|error| {
                    CommandError::Input(format!("could not read {path}: {error}"))
                })?;
                Ok(text.trim_end_matches(['\r', '\n']).to_string())
            }
        }
    }
}

fn optional_text_source(
    args: &mut Args,
    flag: &str,
    file_flag: &str,
) -> Result<Option<TextSource>, CommandError> {
    let inline = args.optional(flag)?;
    let file = args.optional(file_flag)?;
    match (inline, file) {
        (Some(_), Some(_)) => Err(CommandError::Usage(format!(
            "give {flag} or {file_flag}, not both"
        ))),
        (Some(value), None) => Ok(Some(TextSource::Inline(value))),
        (None, Some(path)) => Ok(Some(TextSource::File(path))),
        (None, None) => Ok(None),
    }
}

fn required_text_source(
    args: &mut Args,
    flag: &str,
    file_flag: &str,
) -> Result<TextSource, CommandError> {
    optional_text_source(args, flag, file_flag)?
        .ok_or_else(|| CommandError::Usage(format!("give {flag} or {file_flag}")))
}

/// Combines the workbook's location and any caller-supplied local paths (such
/// as the user's home directory), adding canonical paths when they resolve on
/// disk.
pub(crate) fn effective_local_paths(location: &str, extra: &[String]) -> Vec<String> {
    let mut paths = Vec::new();
    for path in std::iter::once(location).chain(extra.iter().map(String::as_str)) {
        if path.is_empty() {
            continue;
        }
        push_unique(&mut paths, path.to_string());
        if let Ok(canonical) = std::fs::canonicalize(path) {
            push_unique(&mut paths, canonical.display().to_string());
        }
    }
    paths
}

fn push_unique(paths: &mut Vec<String>, candidate: String) {
    if !paths.contains(&candidate) {
        paths.push(candidate);
    }
}

/// The most lines of a handle's detail `show` prints at once. A route used
/// at many sites names a fact on each line.
const HANDLE_PAGE_LINES: usize = 80;

/// What the commands are and how to use them.
pub fn help(command: &str) -> String {
    format!(
        "Commands, run as `{c} <command>`:
  index                      list the pieces and how far each has got
  show <piece> [--page N]    show a piece, such as module/core, clusters or routes/a+b
  show <handle> [--page N]   show a route, fact or item in full, such as route:R12
  judge <module> --concern <text>|--concern-file <path|->
        --kind logic|effect|composition|contract --cluster <name>
        --reason <text>|--reason-file <path|-> --cite <handle> [--cite <handle>...]
                             record a module's decision; recording again replaces it
  defer <module> --reason <text>|--reason-file <path|->
                             record that a module was considered and left undecided
  clusters <name>...         record the cluster list, top to bottom; replaces it
  relate <routes piece> --kind <kind> --reason <text>|--reason-file <path|-> --cite <handle>...
                             record a relationship; prints its identifier
        kinds: direct-use, implements, wires, supplies-input, full-injection,
               adapted-injection, incidental, other:<name>
  withdraw <relationship>    remove a relationship by its identifier
  skip-route <route> --reason <text>|--reason-file <path|->
                             record that a route was considered and carries no relationship
  skip-rest <routes piece> --reason <text>|--reason-file <path|->
                             set aside every route of the piece that no relationship
                             cites and that is not set aside already
  reopen <route>             undo setting aside one route
  reopen <routes piece> [--reason <text>] [--reason-file <path|->]
                             undo setting aside every route of the piece with that
                             reason, or every set-aside route of the piece
  check                      list every problem and warning
  submit                     check, then mark the answers as finished
Pass free text with `--reason-file -` or `--concern-file -` in a single-quoted
heredoc (`<<'EOF' ... EOF`), or from a file (`<path>`). Never put free text in
double quotes: the shell expands `$VAR` (such as `$PATH`) and backticks into
the recorded answer. Only one of `--concern-file` and `--reason-file` may read `-`.
Routes may be named by their workbook handle (route:<id>) or by the route ID shown in map.toml.
Each answer is checked when it is recorded. A problem refuses it; a warning keeps it.
To reuse still-valid answers from an older workbook on a new commit (read-only),
run `sst map --workbook <new dir> --reuse-answers <old dir>`.",
        c = command
    )
}

/// The instructions' step for the cluster list.
fn clusters_step(workbook: &Workbook) -> String {
    match &workbook.fixed_clusters {
        Some(fixed) => format!(
            "2. The clusters are fixed, from top to bottom: {}. Every module
   judgment names one of them. Defer a module that fits none, and say why.
   The `clusters` piece only states the list; there is nothing to record.",
            fixed.join(", ")
        ),
        None => "2. The `clusters` piece. List every cluster name you used, from top to
   bottom: first the program's cluster, which uses the others, and last the
   foundations. A module's cluster should sit at or above every cluster it
   uses; `check` warns when a module uses one listed above its own."
            .to_string(),
    }
}

/// How to work through a workbook, written beside it.
pub fn instructions(command: &str, workbook: &Workbook) -> String {
    format!(
        "# Evaluating {project}

This workbook presents the source evidence for {project} (graph `{graph}`).
Your job is to judge what each module is for and what its connections mean,
citing the evidence for each answer.

Work in this order:

1. Module pieces (`module/...`). For each module, record its concern (what it
   is responsible for, without naming who uses it), its kind, and the cluster
   it belongs to. Defer it, with a reason, if the evidence does not settle it.
{clusters}
3. Routes pieces (`routes/...`). For the routes in each piece, record the
   relationships they show, or set a route aside with a reason. One
   relationship can cite routes from several pieces. A relationship needs
   only the routes that show it, not every route of the same kind. The
   kinds, with the direction the map draws each one's arrow:
{kinds}
   Two modules can have several relationships, such as full-injection and
   direct-use when the receiving module also uses the implementation.

A large project has far more routes than anyone can judge one by one. Every
module decision and the cluster list matter most. Then judge the pieces
between two modules, since they show how the architecture is joined. A route
you leave alone stays on the map as unreviewed, which is allowed. When the
rest of a piece is routine, such as formatting calls or reads of a
dependency's helpers, `skip-rest` sets it aside in one step with one reason.
The map keeps the reason and labels these routes set aside, separately from
unreviewed routes. Do not both cite a route in a relationship and set it aside.
If you set a route or group aside by mistake, undo it with `reopen`.
Each module piece counts its routes by where they lead and names the piece
that lists them.

Cite evidence by handle: `route:<id>`, `fact:<id>` or `item:<id>`. Each piece
lists the handles it covers; `{c} show <handle>` shows one in full. Read the
source in the project checkout when the evidence needs it.

Pass free text (`--reason`, `--concern`) with `--reason-file -` or
`--concern-file -` in a single-quoted heredoc (`<<'EOF' ... EOF`), or from a
file (`--reason-file <path>`). Never put free text in double quotes: the shell
expands `$VAR` (such as `$PATH` or `$HOME`) and backticks before `{c}` sees
it, leaking local paths into the map. Example:

```sh
{c} relate routes/a+b --kind direct-use --cite route:R1 --reason-file - <<'EOF'
Reads $PATH to locate the helper binary.
EOF
```

For `judge`, pass one field with a single-quoted heredoc (`--reason-file -`)
and the other in single quotes or from a file, since standard input (`-`) can
only be read once. Answers containing local paths or expanded path lists are
refused.

Pieces are independent once the module pieces are done, so several workers
can take different pieces at the same time.

When `{c} index` shows every piece done and `{c} check` finds no problems
(review any warnings, such as `other:` roles or upward cluster uses), run
`{c} submit`. It prints how many modules, relationships and set-aside routes
the answers hold; report those counts, not counts from the project's own
documents, which can list modules the graph does not have.

{help}
",
        project = workbook.project,
        graph = workbook.graph,
        c = command,
        help = help(command),
        clusters = clusters_step(workbook),
        kinds = checking::RELATIONSHIP_KINDS
    )
}

fn index(
    workbook: &Workbook,
    answers: &answers::Answers,
    args: &mut Args,
    out: &mut dyn Write,
) -> Result<Outcome, CommandError> {
    args.finish()?;
    writeln!(
        out,
        "Workbook for {} (graph {})",
        workbook.project, workbook.graph
    )?;
    for ((id, progress), piece) in checking::progress(workbook, answers)
        .iter()
        .zip(&workbook.pieces)
    {
        let state = match progress {
            Progress::NotStarted => "not started".to_string(),
            Progress::Partly { done, of } => format!("{done} of {of} routes"),
            Progress::Done => "done".to_string(),
        };
        let pages = match piece.pages.len() {
            1 => String::new(),
            n => format!(", {n} pages"),
        };
        writeln!(out, "  {:<12} {}  {}{pages}", state, id.0, piece.title)?;
    }
    Ok(Outcome::Done)
}

fn show(
    workbook: &Workbook,
    answers: &answers::Answers,
    args: &mut Args,
    out: &mut dyn Write,
) -> Result<Outcome, CommandError> {
    let target = args.required_positional("a piece or handle")?;
    let page = match args.optional("--page")? {
        Some(text) => text
            .parse::<usize>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| {
                CommandError::Usage(format!("--page takes a page number, not {text:?}"))
            })?,
        None => 1,
    };
    args.finish()?;
    let handle = if workbook.refs.contains_key(&target) {
        Some(target.clone())
    } else if workbook.piece(&PieceId(target.clone())).is_none() {
        workbook.route_handle(&target)
    } else {
        None
    };
    if let Some(handle) = handle {
        let info = &workbook.refs[&handle];
        let lines: Vec<&str> = info.detail.lines().collect();
        let pages: Vec<&[&str]> = lines.chunks(HANDLE_PAGE_LINES).collect();
        let Some(shown) = pages.get(page - 1) else {
            return Err(CommandError::Usage(format!(
                "{handle} has {} pages",
                pages.len()
            )));
        };
        writeln!(out, "{}", shown.join("\n"))?;
        if pages.len() > 1 {
            writeln!(
                out,
                "(page {page} of {}; `show {handle} --page N` shows another)",
                pages.len()
            )?;
        }
        return Ok(Outcome::Done);
    }
    let Some(piece) = workbook.piece(&PieceId(target.clone())) else {
        return Err(CommandError::Usage(format!(
            "{target:?} is neither a piece nor a route, fact or item handle; `index` lists the pieces"
        )));
    };
    let Some(text) = piece.pages.get(page - 1) else {
        return Err(CommandError::Usage(format!(
            "{} has {} pages",
            piece.id.0,
            piece.pages.len()
        )));
    };
    writeln!(out, "{text}")?;
    let recorded = answers.get(&piece.id);
    match &piece.subject {
        PieceSubject::Module { module } => {
            writeln!(out, "Recorded decision:")?;
            match recorded.and_then(|a| a.modules.get(module)) {
                Some(answer) => writeln!(out, "  {}", decision_text(answer))?,
                None => writeln!(out, "  none yet")?,
            }
        }
        PieceSubject::Clusters => {
            writeln!(out, "Module decisions so far:")?;
            for (module, answer) in answers.values().flat_map(|a| &a.modules) {
                writeln!(out, "  module:{module}: {}", decision_text(answer))?;
            }
            match (
                &workbook.fixed_clusters,
                recorded.and_then(|a| a.clusters.as_ref()),
            ) {
                (Some(fixed), _) => writeln!(out, "Fixed cluster list: {}", fixed.join(", "))?,
                (None, Some(list)) => writeln!(out, "Recorded cluster list: {}", list.join(", "))?,
                (None, None) => writeln!(out, "No cluster list recorded yet.")?,
            }
        }
        PieceSubject::Routes { modules, .. } => {
            writeln!(out, "Decisions for these modules:")?;
            for module in modules {
                let answer = answers
                    .get(&PieceId::module(module))
                    .and_then(|a| a.modules.get(module));
                let text = answer
                    .map(decision_text)
                    .unwrap_or_else(|| "none yet".into());
                writeln!(out, "  module:{module}: {text}")?;
            }
            if let Some(recorded) = recorded {
                for (id, relationship) in &recorded.relationships {
                    writeln!(
                        out,
                        "Relationship {id}: {}, citing {}. {}",
                        relationship.kind,
                        relationship.cite.join(", "),
                        relationship.reason
                    )?;
                }
                for (route, reason) in &recorded.set_aside {
                    writeln!(out, "Set aside {route}: {reason}")?;
                }
            }
        }
    }
    Ok(Outcome::Done)
}

fn check(
    workbook: &Workbook,
    answers: &answers::Answers,
    args: &mut Args,
    local_paths: &[String],
    out: &mut dyn Write,
) -> Result<Outcome, CommandError> {
    args.finish()?;
    let review = checking::review_with_local_paths(workbook, answers, local_paths);
    print_findings(out, "Problem", &review.problems)?;
    print_findings(out, "Warning", &review.warnings)?;
    let progress = checking::progress(workbook, answers);
    let open = progress
        .iter()
        .filter(|(_, p)| *p != Progress::Done)
        .count();
    writeln!(
        out,
        "{} problems, {} warnings; {open} of {} pieces not done.",
        review.problems.len(),
        review.warnings.len(),
        progress.len()
    )?;
    Ok(if review.problems.is_empty() {
        Outcome::Done
    } else {
        Outcome::Refused
    })
}

fn submit(
    workbook: &Workbook,
    answers: &answers::Answers,
    args: &mut Args,
    store: &dyn WorkbookStore,
    local_paths: &[String],
    out: &mut dyn Write,
) -> Result<Outcome, CommandError> {
    if check(workbook, answers, args, local_paths, out)? == Outcome::Refused {
        writeln!(
            out,
            "Not submitted. Fix the problems above, then submit again."
        )?;
        return Ok(Outcome::Refused);
    }
    store.set_submitted(true)?;
    writeln!(out, "Submitted: {}.", answer_counts(workbook, answers))?;
    Ok(Outcome::Done)
}

/// What the answers hold, counted from the workbook's own answers, for the
/// evaluator to report: the project's own documents may list other modules.
fn answer_counts(workbook: &Workbook, answers: &answers::Answers) -> String {
    let modules = answers.values().flat_map(|piece| piece.modules.values());
    let (mut judged, mut deferred) = (0, 0);
    for module in modules {
        match module {
            ModuleAnswer::Judged { .. } => judged += 1,
            ModuleAnswer::Deferred { .. } => deferred += 1,
        }
    }
    let relationships: usize = answers
        .values()
        .map(|piece| piece.relationships.len())
        .sum();
    let set_aside: usize = answers.values().map(|piece| piece.set_aside.len()).sum();
    let in_graph = workbook.modules.len();
    format!(
        "{judged} of {in_graph} modules judged and {deferred} deferred, {relationships} relationships, {set_aside} routes set aside"
    )
}

fn print_findings(out: &mut dyn Write, label: &str, findings: &[Finding]) -> std::io::Result<()> {
    for finding in findings {
        writeln!(
            out,
            "  {label} ({}): {}",
            subject_text(&finding.subject),
            finding.message
        )?;
    }
    Ok(())
}

pub(crate) fn subject_text(subject: &checking::Subject) -> String {
    use checking::Subject;
    match subject {
        Subject::Module(module) => format!("module:{module}"),
        Subject::Clusters => "the cluster list".into(),
        Subject::Relationship(id) => format!("relationship {id}"),
        Subject::Withdrawn(id) => format!("the withdrawal of {id}"),
        Subject::SetAside(route) => format!("{route} as set aside"),
        Subject::Reopened(route) => format!("the reopening of {route}"),
        Subject::ReopenedPiece(piece) => format!("reopening in {}", piece.0),
        Subject::Piece(piece) => piece.0.clone(),
        Subject::OtherRole(name) => format!("other:{name}"),
    }
}

fn decision_text(answer: &ModuleAnswer) -> String {
    match answer {
        ModuleAnswer::Judged {
            concern,
            kind,
            cluster,
            ..
        } => format!("{kind} in {cluster}: {concern}"),
        ModuleAnswer::Deferred { reason } => format!("deferred: {reason}"),
    }
}

#[cfg(test)]
mod tests;
