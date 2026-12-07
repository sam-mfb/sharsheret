//! A module's label: the kind its developer declares it to be, and any
//! dependencies the developer approves although the rules forbid them.
//!
//! The label lives in a file named [`LABEL_FILE`] in the module's directory,
//! whatever the language:
//!
//! ```toml
//! kind = "logic"                # logic | effect | composition | contract
//!
//! [[allow-dependency]]
//! module = "system-clock"
//! reason = "Reads the clock only in its test stand-in."
//! ```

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
    pub kind: Kind,
    pub allowed_dependencies: Vec<AllowedDependency>,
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
    kind: String,
    #[serde(default)]
    allow_dependency: Vec<AllowedForm>,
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
    Ok(ModuleLabel {
        kind,
        allowed_dependencies,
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
        assert!(parse("kind = \"logic\"\nconcern = \"x\"").is_err());
        assert!(parse("").is_err());
    }
}
