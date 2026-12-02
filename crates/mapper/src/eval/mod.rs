//! Running `sst eval`: the manual evaluator's answer commands, for the
//! workbook in one directory.

use crate::implementations::eval_command;
use graph_evaluator_manual::commands::{self, CommandError, Outcome};
use graph_evaluator_manual::store::DirStore;
use std::path::PathBuf;

/// One answer command for one workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalCommand {
    /// The directory holding the workbook, as given to `sst map --workbook`.
    pub workbook: PathBuf,
    /// The command and its arguments, such as `show module:core`.
    pub arguments: Vec<String>,
}

/// Runs the command against the workbook, writing what it shows to `out`.
pub fn eval(command: &EvalCommand, out: &mut dyn std::io::Write) -> Result<Outcome, CommandError> {
    eval_with_io(command, &mut std::io::empty(), out, &[])
}

/// Runs the command against the workbook, reading `-` text flags from `input`,
/// writing what it shows to `out`, and refusing any local paths in
/// `local_paths` (in addition to the workbook's own folder).
pub fn eval_with_io(
    command: &EvalCommand,
    input: &mut dyn std::io::Read,
    out: &mut dyn std::io::Write,
    local_paths: &[String],
) -> Result<Outcome, CommandError> {
    commands::run_with_io(
        &eval_command(&command.workbook),
        &command.arguments,
        &DirStore::new(command.workbook.clone()),
        input,
        out,
        local_paths,
    )
}

/// Whether the command stopped only because its reader went away, as when
/// its output is piped into `head`. That ends the command without an error.
pub fn reader_left(error: &CommandError) -> bool {
    matches!(error, CommandError::Output(e) if e.kind() == std::io::ErrorKind::BrokenPipe)
}

#[cfg(test)]
mod tests;
