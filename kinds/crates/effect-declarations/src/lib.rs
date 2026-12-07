//! Declarations of which operations in outside packages are effects.
//!
//! The analysis does not read outside packages' code, so what their
//! operations do is declared. A declaration file names packages. Each has a
//! default classification and may classify paths within it; the longest
//! declared path that is a prefix of an operation's path decides, matching
//! whole `::` segments. A package the declarations do not name is
//! undetermined.
//!
//! ```toml
//! [packages.std]
//! version = "toolchain"         # what the declaration describes; optional
//! default = "pure"              # pure | undetermined | effect:<category>
//! [packages.std.paths]
//! "std::fs" = "effect:io"
//! "std::fs::FileType" = "pure"
//! ```
//!
//! Declaration sets are layered: [`Declarations::over`] puts a project's own
//! declarations over a shipped set. For a package the upper set names, its
//! paths are consulted first, then its default if it gives one, then the
//! lower set.

use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Classification {
    Pure,
    Undetermined,
    /// An effect, with a category such as `io`, `clock` or `panic`.
    Effect(String),
}

/// A classification with the declaration that gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classified {
    pub classification: Classification,
    /// The source label of the declaration file that decided, or `None`
    /// when no declaration names the package.
    pub declared_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{source_label}: {message}")]
pub struct DeclarationError {
    pub source_label: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Declarations {
    /// From the uppermost layer down.
    layers: Vec<Layer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Layer {
    source_label: String,
    packages: BTreeMap<String, Package>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    version: Option<String>,
    default: Option<Classification>,
    paths: Vec<(Vec<String>, Classification)>,
}

/// A package version a declaration describes, for comparison with the build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredVersion {
    pub package: String,
    pub version: String,
    pub source_label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileForm {
    #[serde(default)]
    packages: BTreeMap<String, PackageForm>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackageForm {
    version: Option<String>,
    default: Option<String>,
    #[serde(default)]
    paths: BTreeMap<String, String>,
}

impl Declarations {
    /// Reads one declaration file. `source_label` names it in results and
    /// errors, such as its path.
    pub fn parse(text: &str, source_label: &str) -> Result<Declarations, DeclarationError> {
        let error = |message: String| DeclarationError {
            source_label: source_label.to_string(),
            message,
        };
        let form: FileForm = toml::from_str(text).map_err(|e| error(e.to_string()))?;
        let mut packages = BTreeMap::new();
        for (name, package) in form.packages {
            let default = package
                .default
                .as_deref()
                .map(classification)
                .transpose()
                .map_err(|m| error(format!("package {name}: default: {m}")))?;
            let mut paths = Vec::new();
            for (path, value) in package.paths {
                let segments = segments(&path);
                if segments.first() != Some(&name) {
                    return Err(error(format!(
                        "package {name}: path {path:?} does not start with the package name"
                    )));
                }
                let class =
                    classification(&value).map_err(|m| error(format!("path {path:?}: {m}")))?;
                paths.push((segments, class));
            }
            packages.insert(
                name,
                Package {
                    version: package.version,
                    default,
                    paths,
                },
            );
        }
        Ok(Declarations {
            layers: vec![Layer {
                source_label: source_label.to_string(),
                packages,
            }],
        })
    }

    /// These declarations laid over `lower`, which they take precedence over.
    pub fn over(mut self, lower: Declarations) -> Declarations {
        self.layers.extend(lower.layers);
        self
    }

    /// How the operation at `path` in `package` is declared.
    pub fn classify(&self, package: &str, path: &str) -> Classified {
        let path = segments(path);
        for layer in &self.layers {
            let Some(declared) = layer.packages.get(package) else {
                continue;
            };
            let longest = declared
                .paths
                .iter()
                .filter(|(prefix, _)| path.starts_with(prefix))
                .max_by_key(|(prefix, _)| prefix.len());
            if let Some(class) = longest
                .map(|(_, class)| class)
                .or(declared.default.as_ref())
            {
                return Classified {
                    classification: class.clone(),
                    declared_by: Some(layer.source_label.clone()),
                };
            }
        }
        Classified {
            classification: Classification::Undetermined,
            declared_by: None,
        }
    }

    /// The versions the declarations say they describe, uppermost first.
    pub fn versions(&self) -> Vec<DeclaredVersion> {
        self.layers
            .iter()
            .flat_map(|layer| {
                layer.packages.iter().filter_map(|(name, package)| {
                    package.version.as_ref().map(|version| DeclaredVersion {
                        package: name.clone(),
                        version: version.clone(),
                        source_label: layer.source_label.clone(),
                    })
                })
            })
            .collect()
    }

    /// The source labels of every layer, uppermost first.
    pub fn sources(&self) -> Vec<String> {
        self.layers.iter().map(|l| l.source_label.clone()).collect()
    }
}

fn segments(path: &str) -> Vec<String> {
    path.split("::").map(str::to_string).collect()
}

fn classification(text: &str) -> Result<Classification, String> {
    match text {
        "pure" => Ok(Classification::Pure),
        "undetermined" => Ok(Classification::Undetermined),
        _ => match text.strip_prefix("effect:") {
            Some(category) if !category.is_empty() => Ok(Classification::Effect(category.into())),
            _ => Err(format!(
                "{text:?} is not pure, undetermined or effect:<category>"
            )),
        },
    }
}

#[cfg(test)]
mod tests;
