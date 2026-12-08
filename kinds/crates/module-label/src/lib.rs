//! Modules and their labels.
//!
//! A module is a directory holding a label file named [`LABEL_FILE`],
//! whatever the language. Every package at or below that directory belongs
//! to the module, unless a nearer directory has its own label file. A
//! module can therefore span several packages, such as a library and a
//! helper program it builds. A package with no label file at or above it is
//! a module of its own, unlabeled.
//!
//! The label states the module's concern, the kind its developer declares
//! it to be, and any dependencies the developer approves although the rules
//! forbid them. The concern is for people to read; nothing checks it. A
//! contract that fewer than two other modules depend on can say why.
//!
//! ```toml
//! concern = "Works out when the next run is due."
//! kind = "logic"                # logic | effect | composition | contract
//!
//! [[allow-dependency]]
//! module = "system-clock"
//! reason = "Reads the clock only in its test stand-in."
//! ```
//!
//! ```toml
//! kind = "contract"
//! allow-few-dependents = "Implemented by plugins outside this project."
//! ```
//!
//! A module is named after its directory's last component, or the whole
//! path when two modules would share that name. An unlabeled package's
//! module is named after the package.

mod modules;

pub use modules::{LabelState, ModuleEntry, ModuleName, Modules, group, label_dirs};

use serde::Deserialize;

/// The name of a module's label file.
pub const LABEL_FILE: &str = "module.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Logic,
    Effect,
    Composition,
    Contract,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Logic => "logic",
            Kind::Effect => "effect",
            Kind::Composition => "composition",
            Kind::Contract => "contract",
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleLabel {
    /// What the module is responsible for, in the developer's words. Optional.
    pub concern: Option<String>,
    pub kind: Kind,
    pub allowed_dependencies: Vec<AllowedDependency>,
    /// Why a contract may have fewer than two dependent modules, if it may.
    pub allow_few_dependents: Option<String>,
}

/// A dependency the developer approves despite the rules, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedDependency {
    pub module: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct LabelError {
    pub message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct LabelForm {
    concern: Option<String>,
    kind: String,
    #[serde(default)]
    allow_dependency: Vec<AllowedForm>,
    allow_few_dependents: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowedForm {
    module: String,
    reason: String,
}

/// Reads a label file's text.
pub fn parse(text: &str) -> Result<ModuleLabel, LabelError> {
    let form: LabelForm = toml::from_str(text).map_err(|e| LabelError {
        message: e.to_string(),
    })?;
    let kind = match form.kind.as_str() {
        "logic" => Kind::Logic,
        "effect" => Kind::Effect,
        "composition" => Kind::Composition,
        "contract" => Kind::Contract,
        other => {
            return Err(LabelError {
                message: format!(
                    "{other:?} is not a kind: use logic, effect, composition or contract"
                ),
            });
        }
    };
    let mut allowed_dependencies = Vec::new();
    for allowed in form.allow_dependency {
        if allowed.reason.trim().is_empty() {
            return Err(LabelError {
                message: format!(
                    "the allowed dependency on {} gives no reason",
                    allowed.module
                ),
            });
        }
        allowed_dependencies.push(AllowedDependency {
            module: allowed.module,
            reason: allowed.reason,
        });
    }
    let concern = match form.concern {
        Some(concern) if concern.trim().is_empty() => {
            return Err(LabelError {
                message: "the concern is empty: state it or leave it out".to_string(),
            });
        }
        Some(concern) => Some(concern.trim().to_string()),
        None => None,
    };
    let allow_few_dependents = match form.allow_few_dependents {
        Some(reason) if reason.trim().is_empty() => {
            return Err(LabelError {
                message: "allow-few-dependents gives no reason".to_string(),
            });
        }
        reason => reason.map(|r| r.trim().to_string()),
    };
    Ok(ModuleLabel {
        concern,
        kind,
        allowed_dependencies,
        allow_few_dependents,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_kind_and_its_allowed_dependencies() {
        let label = parse(
            "kind = \"logic\"\n[[allow-dependency]]\nmodule = \"clock\"\nreason = \"test only\"\n",
        )
        .unwrap();
        assert_eq!(label.kind, Kind::Logic);
        assert_eq!(
            label.allowed_dependencies,
            vec![AllowedDependency {
                module: "clock".into(),
                reason: "test only".into()
            }]
        );
    }

    #[test]
    fn reads_an_optional_concern() {
        let label = parse("concern = \"  Tells the time.  \"\nkind = \"effect\"\n").unwrap();
        assert_eq!(label.concern.as_deref(), Some("Tells the time."));
        assert_eq!(parse("kind = \"effect\"").unwrap().concern, None);
        assert!(
            parse("concern = \" \"\nkind = \"effect\"")
                .unwrap_err()
                .message
                .contains("concern is empty")
        );
    }

    #[test]
    fn reads_an_allowance_for_few_dependents() {
        let label = parse("kind = \"contract\"\nallow-few-dependents = \"plugins\"").unwrap();
        assert_eq!(label.allow_few_dependents.as_deref(), Some("plugins"));
        assert_eq!(
            parse("kind = \"contract\"").unwrap().allow_few_dependents,
            None
        );
        assert!(
            parse("kind = \"contract\"\nallow-few-dependents = \"\"")
                .unwrap_err()
                .message
                .contains("gives no reason")
        );
    }

    #[test]
    fn reads_each_kind() {
        for kind in [Kind::Logic, Kind::Effect, Kind::Composition, Kind::Contract] {
            assert_eq!(parse(&format!("kind = \"{kind}\"")).unwrap().kind, kind);
        }
    }

    #[test]
    fn refuses_unknown_kinds_missing_reasons_and_unknown_fields() {
        assert!(
            parse("kind = \"utility\"")
                .unwrap_err()
                .message
                .contains("not a kind")
        );
        assert!(
            parse("kind = \"logic\"\n[[allow-dependency]]\nmodule = \"x\"\nreason = \" \"")
                .unwrap_err()
                .message
                .contains("gives no reason")
        );
        assert!(parse("kind = \"logic\"\nconcerns = \"x\"").is_err());
        assert!(parse("").is_err());
    }
}
