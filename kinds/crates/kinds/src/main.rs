//! `sst-kinds <project root> [--declarations <file>] [--work-dir <dir>]`
//!
//! Checks each module of a Rust workspace against the kind its label file
//! declares, and prints the report. The shipped standard-library
//! declarations are always used; `--declarations` lays a project's own over
//! them, and defaults to `declarations.toml` at the project root when that
//! file exists. Exits with 1 when there are violations, 2 when the check
//! could not run.

use effect_declarations::Declarations;
use facts_rust::{PINNED_TOOLCHAIN, RustFacts, build_driver};
use kind_check::{LabelState, Severity, check};
use kind_facts::FactGatherer;
use module_label::LABEL_FILE;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

const SHIPPED_DECLARATIONS: &str = include_str!("../../../declarations/rust-std.toml");
const SHIPPED_LABEL: &str = "shipped rust-std.toml";

struct Options {
    root: PathBuf,
    declarations: Option<PathBuf>,
    work_dir: PathBuf,
}

// sst-allow(effect): The program receives its configuration from the command line.
fn main() -> ExitCode {
    let options = match options(std::env::args().skip(1).collect()) {
        Ok(options) => options,
        Err(message) => {
            console::error(&message);
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(violations) if violations > 0 => ExitCode::from(1),
        Ok(_) => ExitCode::SUCCESS,
        Err(message) => {
            console::error(&message);
            ExitCode::from(2)
        }
    }
}

fn run(options: &Options) -> Result<usize, String> {
    let shipped =
        Declarations::parse(SHIPPED_DECLARATIONS, SHIPPED_LABEL).map_err(|e| e.to_string())?;
    let project_file = options
        .declarations
        .clone()
        .unwrap_or_else(|| options.root.join("declarations.toml"));
    let declarations = match project_files::read_optional(&project_file)? {
        Some(text) => Declarations::parse(&text, &label(&project_file, &options.root))
            .map_err(|e| e.to_string())?
            .over(shipped),
        None if options.declarations.is_some() => {
            return Err(format!("{} does not exist", project_file.display()));
        }
        None => shipped,
    };

    let driver =
        build_driver(PINNED_TOOLCHAIN, &options.work_dir.join("driver")).map_err(|e| e.message)?;
    let gatherer = RustFacts {
        toolchain: PINNED_TOOLCHAIN.to_string(),
        driver,
        work_dir: options.work_dir.clone(),
    };
    let facts = gatherer.gather(&options.root).map_err(|e| e.message)?;

    let mut labels = BTreeMap::new();
    for (name, module) in &facts.modules {
        let path = options.root.join(&module.dir).join(LABEL_FILE);
        let state = match project_files::read_optional(&path) {
            Ok(Some(text)) => match module_label::parse(&text) {
                Ok(label) => LabelState::Labeled(label),
                Err(e) => LabelState::Invalid(e.message),
            },
            Ok(None) => LabelState::Missing,
            Err(message) => LabelState::Invalid(message),
        };
        labels.insert(name.clone(), state);
    }

    let report = check(&facts, &labels, &declarations);
    console::out(&report.render());
    Ok(report.count(Severity::Violation))
}

/// A path as the report names it: relative to the project root when inside it.
fn label(path: &std::path::Path, root: &std::path::Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn options(args: Vec<String>) -> Result<Options, String> {
    const USAGE: &str =
        "usage: sst-kinds <project root> [--declarations <file>] [--work-dir <dir>]";
    let mut root = None;
    let mut declarations = None;
    let mut work_dir = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--declarations" => declarations = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--work-dir" => work_dir = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            _ if arg.starts_with('-') || root.is_some() => return Err(USAGE.to_string()),
            _ => root = Some(PathBuf::from(arg)),
        }
    }
    let root = root.ok_or(USAGE)?;
    let work_dir = work_dir.unwrap_or_else(|| root.join("target").join("sst-kinds"));
    // Cargo runs the driver from the project root, so the path must not be relative.
    let work_dir = std::path::absolute(&work_dir)
        .map_err(|e| format!("cannot resolve {}: {e}", work_dir.display()))?;
    Ok(Options {
        work_dir,
        root,
        declarations,
    })
}
