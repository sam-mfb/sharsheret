//! Runs Cargo with the pinned toolchain and the driver.

use crate::assemble;
use facts_rust_records::{RECORDS_DIR_VAR, read_records};
use kind_facts::{FactGatherer, GatherError, ProjectFacts};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Gathers facts by checking the workspace with `toolchain` and the driver at
/// `driver`. Build products and records go under `work_dir`, which is reused
/// between runs so outside packages are not rebuilt each time.
pub struct RustFacts {
    pub toolchain: String,
    pub driver: PathBuf,
    pub work_dir: PathBuf,
}

/// Builds the driver with `toolchain` into `target_dir` and returns the path
/// of the executable. The toolchain needs its `rustc-dev` component.
pub fn build_driver(toolchain: &str, target_dir: &Path) -> Result<PathBuf, GatherError> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("driver");
    let sysroot = run(
        Command::new("rustup").args(["run", toolchain, "rustc", "--print", "sysroot"]),
        "rustc --print sysroot",
    )?;
    let sysroot = String::from_utf8_lossy(&sysroot.stdout).trim().to_string();
    run(
        Command::new("rustup")
            .args([
                "run",
                toolchain,
                "cargo",
                "build",
                "--release",
                "--manifest-path",
            ])
            .arg(source.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(target_dir)
            // The driver uses the compiler's unstable interface.
            .env("RUSTC_BOOTSTRAP", "1")
            // It loads the compiler's shared library from the toolchain.
            .env("RUSTFLAGS", format!("-C link-arg=-Wl,-rpath,{sysroot}/lib")),
        "building the rustc driver",
    )?;
    Ok(target_dir.join("release").join("sst-kinds-rustc-driver"))
}

impl RustFacts {
    fn cargo(&self, root: &Path) -> Command {
        let mut command = Command::new("rustup");
        command
            .args(["run", &self.toolchain, "cargo"])
            .current_dir(root);
        command
    }
}

impl FactGatherer for RustFacts {
    fn gather(&self, root: &Path) -> Result<ProjectFacts, GatherError> {
        let root = root
            .canonicalize()
            .map_err(|e| error(format!("cannot open {}: {e}", root.display())))?;
        let metadata = run(
            self.cargo(&root)
                .args(["metadata", "--format-version", "1"]),
            "cargo metadata",
        )?;
        let workspace = assemble::workspace(&String::from_utf8_lossy(&metadata.stdout), &root)
            .map_err(error)?;

        let target_dir = self.work_dir.join("target");
        let records = self.work_dir.join("records");
        if records.exists() {
            fs::remove_dir_all(&records).map_err(|e| io_error("cannot clear", &records, e))?;
        }
        fs::create_dir_all(&records).map_err(|e| io_error("cannot create", &records, e))?;
        // Cargo skips crates it has already checked, and a skipped crate
        // writes no records, so the members are cleared first.
        let mut clean = self.cargo(&root);
        clean.args(["clean", "--target-dir"]).arg(&target_dir);
        for member in workspace.modules.keys() {
            clean.args(["-p", member]);
        }
        run(&mut clean, "cargo clean")?;
        run(
            self.cargo(&root)
                .args(["check", "--workspace", "--lib", "--bins", "--target-dir"])
                .arg(&target_dir)
                .env("RUSTC_WORKSPACE_WRAPPER", &self.driver)
                .env(RECORDS_DIR_VAR, &records),
            "cargo check",
        )?;

        let mut files: Vec<PathBuf> = fs::read_dir(&records)
            .map_err(|e| io_error("cannot read", &records, e))?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<Result<_, _>>()
            .map_err(|e| io_error("cannot read", &records, e))?;
        files.sort();
        let mut crates = Vec::new();
        for file in files {
            let reader = File::open(&file).map_err(|e| io_error("cannot open", &file, e))?;
            crates.push(
                read_records(BufReader::new(reader))
                    .map_err(|e| io_error("cannot read", &file, e))?,
            );
        }
        Ok(assemble::facts(workspace, crates, &root))
    }
}

fn run(command: &mut Command, what: &str) -> Result<Output, GatherError> {
    let output = command
        .output()
        .map_err(|e| error(format!("{what}: {e}")))?;
    if !output.status.success() {
        return Err(error(format!(
            "{what} failed ({}):\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(output)
}

fn error(message: String) -> GatherError {
    GatherError { message }
}

fn io_error(what: &str, path: &Path, e: impl std::fmt::Display) -> GatherError {
    error(format!("{what} {}: {e}", path.display()))
}
