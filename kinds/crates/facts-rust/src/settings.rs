//! Which Cargo workspaces make up the project.
//!
//! By default the project is the one workspace at its root. A project whose
//! code spans several workspaces lists them in the `rust` section of its
//! settings file, paths relative to the project root:
//!
//! ```toml
//! [[rust.workspace]]
//! path = "."
//!
//! [[rust.workspace]]
//! path = "crates/facts-rust/driver"
//! allow-unstable = true
//! ```
//!
//! `allow-unstable` checks that workspace with the compiler's unstable
//! features enabled (`RUSTC_BOOTSTRAP=1`), for code such as a compiler
//! plug-in that needs them. It is off unless set.

use serde::Deserialize;

/// A Cargo workspace to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustWorkspace {
    /// Relative to the project root.
    pub path: String,
    pub allow_unstable: bool,
}

#[derive(Deserialize)]
struct SettingsForm {
    rust: Option<RustForm>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RustForm {
    workspace: Vec<WorkspaceForm>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct WorkspaceForm {
    path: String,
    #[serde(default)]
    allow_unstable: bool,
}

/// The workspaces the settings file's text lists, or the root workspace
/// when there is no file or it has no `rust` section. Other sections are
/// left to their own readers.
pub fn workspaces(settings: Option<&str>) -> Result<Vec<RustWorkspace>, String> {
    let root = vec![RustWorkspace {
        path: ".".into(),
        allow_unstable: false,
    }];
    let Some(text) = settings else {
        return Ok(root);
    };
    let form: SettingsForm = toml::from_str(text).map_err(|e| e.to_string())?;
    let Some(rust) = form.rust else {
        return Ok(root);
    };
    if rust.workspace.is_empty() {
        return Err("the rust section lists no workspace".into());
    }
    Ok(rust
        .workspace
        .into_iter()
        .map(|w| RustWorkspace {
            path: w.path,
            allow_unstable: w.allow_unstable,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_settings_the_project_is_its_root_workspace() {
        let root = vec![RustWorkspace {
            path: ".".into(),
            allow_unstable: false,
        }];
        assert_eq!(workspaces(None), Ok(root.clone()));
        assert_eq!(workspaces(Some("[other]\nx = 1\n")), Ok(root));
    }

    #[test]
    fn listed_workspaces_are_read_in_order() {
        let text = "[[rust.workspace]]\npath = \".\"\n[[rust.workspace]]\npath = \"driver\"\nallow-unstable = true\n";
        assert_eq!(
            workspaces(Some(text)),
            Ok(vec![
                RustWorkspace {
                    path: ".".into(),
                    allow_unstable: false
                },
                RustWorkspace {
                    path: "driver".into(),
                    allow_unstable: true
                },
            ])
        );
    }

    #[test]
    fn malformed_settings_are_refused() {
        assert!(workspaces(Some("[rust]\nworkspace = []\n")).is_err());
        assert!(workspaces(Some("[[rust.workspace]]\npath = \".\"\nunstable = true\n")).is_err());
        assert!(workspaces(Some("not toml")).is_err());
    }
}
