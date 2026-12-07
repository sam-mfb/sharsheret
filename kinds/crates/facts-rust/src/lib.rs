//! Gathers the kind checker's facts for a Rust project: one Cargo workspace,
//! or several listed in the project's settings (see [`workspaces`]).
//!
//! Each workspace member is a package. The packages' libraries and binaries
//! are checked with Cargo through a rustc wrapper, the driver in `driver/`,
//! which records every call in their function bodies and every line comment
//! addressed to the checker. Tests, examples and build scripts are not
//! checked. A module's dependencies are the workspace packages its manifest
//! lists as normal dependencies. A member of any listed workspace is project
//! code, even where another workspace uses it as an outside path dependency.
//!
//! A call whose target is chosen by a generic parameter, a trait object or a
//! function value is injected. A call into another crate of the workspace is
//! a project call; any other call names an outside package by its crate
//! name, such as `std` or `serde_json`.
//!
//! The driver links the compiler, so it works only with [`PINNED_TOOLCHAIN`],
//! and the checked project must build with it.

mod assemble;
mod cargo;
mod names;
mod settings;

pub use cargo::{RustFacts, build_driver};
pub use settings::{RustWorkspace, workspaces};

/// The toolchain the driver is written against.
pub const PINNED_TOOLCHAIN: &str = "1.98.1";
