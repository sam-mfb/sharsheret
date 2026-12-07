//! Assembling facts from Cargo's metadata and the driver's records.

use crate::names::plain_path;
use facts_rust_records::{self as r, Dispatch, Record};
use kind_facts::{
    Call, CallTarget, Directive, FunctionId, Gap, Module, ModuleName, ProjectFacts, Span,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The workspace as `cargo metadata` describes it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Workspace {
    /// Package name to module.
    pub modules: BTreeMap<String, Module>,
    /// Crate name of each workspace target to its package.
    pub crates: BTreeMap<String, String>,
    /// Crate name of each outside library to its versions.
    pub package_versions: BTreeMap<String, BTreeSet<String>>,
}

/// Reads `cargo metadata --format-version 1` output for the workspace at `root`.
pub fn workspace(metadata: &str, root: &Path) -> Result<Workspace, String> {
    let value: Value =
        serde_json::from_str(metadata).map_err(|e| format!("cargo metadata output: {e}"))?;
    let members: BTreeSet<&str> = value["workspace_members"]
        .as_array()
        .ok_or("cargo metadata has no workspace_members")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let packages = value["packages"]
        .as_array()
        .ok_or("cargo metadata has no packages")?;
    let member_names: BTreeSet<&str> = packages
        .iter()
        .filter(|p| p["id"].as_str().is_some_and(|id| members.contains(id)))
        .filter_map(|p| p["name"].as_str())
        .collect();
    let mut workspace = Workspace::default();
    for package in packages {
        let name = package["name"].as_str().ok_or("a package has no name")?;
        let is_member = package["id"]
            .as_str()
            .is_some_and(|id| members.contains(id));
        let targets = package["targets"].as_array().cloned().unwrap_or_default();
        if !is_member {
            let version = package["version"].as_str().unwrap_or("?");
            for target in &targets {
                let kinds = target["kind"].as_array().cloned().unwrap_or_default();
                if kinds
                    .iter()
                    .any(|k| matches!(k.as_str(), Some("lib" | "rlib" | "proc-macro")))
                {
                    let crate_name = target["name"].as_str().unwrap_or(name).replace('-', "_");
                    workspace
                        .package_versions
                        .entry(crate_name)
                        .or_default()
                        .insert(version.to_string());
                }
            }
            continue;
        }
        for target in &targets {
            if let Some(target_name) = target["name"].as_str() {
                workspace
                    .crates
                    .insert(target_name.replace('-', "_"), name.to_string());
            }
        }
        let manifest = package["manifest_path"]
            .as_str()
            .ok_or("a package has no manifest_path")?;
        let dir = Path::new(manifest).parent().unwrap_or(Path::new(""));
        let dir = dir
            .strip_prefix(root)
            .unwrap_or(dir)
            .to_string_lossy()
            .to_string();
        let dependencies = package["dependencies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|d| d["kind"].is_null())
            .filter_map(|d| d["name"].as_str())
            .filter(|d| member_names.contains(d))
            .map(|d| ModuleName(d.to_string()))
            .collect();
        workspace
            .modules
            .insert(name.to_string(), Module { dir, dependencies });
    }
    Ok(workspace)
}

/// Builds the facts from the workspace and each compiled crate's records.
pub fn facts(workspace: Workspace, crates: Vec<Vec<Record>>, root: &Path) -> ProjectFacts {
    let mut facts = ProjectFacts {
        modules: workspace
            .modules
            .iter()
            .map(|(name, module)| (ModuleName(name.clone()), module.clone()))
            .collect(),
        package_versions: workspace
            .package_versions
            .iter()
            .map(|(name, versions)| {
                (
                    name.clone(),
                    versions.iter().cloned().collect::<Vec<_>>().join(", "),
                )
            })
            .collect(),
        ..ProjectFacts::default()
    };
    let span = |s: &r::Span| Span {
        file: relative(&s.file, root),
        lo: s.lo,
        hi: s.hi,
        line: s.line,
        column: s.column,
    };
    let module_of = |crate_name: &str| {
        workspace
            .crates
            .get(crate_name)
            .map(|p| ModuleName(p.clone()))
    };
    let mut seen_comments = BTreeSet::new();
    for records in crates {
        let Some(Record::Unit(unit)) = records.first() else {
            facts.gaps.push(Gap {
                module: None,
                reason: "a crate's records have no unit record".into(),
                at: None,
            });
            continue;
        };
        let module = ModuleName(unit.package.clone());
        for record in &records[1..] {
            match record {
                Record::Unit(_) => {}
                Record::Call(call) => {
                    let target = match (&call.callee, call.dispatch) {
                        (_, Dispatch::Contract | Dispatch::Indirect) | (None, _) => {
                            CallTarget::Injected
                        }
                        (Some(callee), Dispatch::Foreign) => CallTarget::Foreign {
                            path: plain_path(&callee.name),
                        },
                        (Some(callee), _) => match module_of(&callee.crate_name) {
                            Some(callee_module) => CallTarget::Project {
                                function: FunctionId {
                                    module: callee_module,
                                    path: callee.path.clone(),
                                },
                                name: plain_path(&callee.name),
                            },
                            None => CallTarget::External {
                                package: callee.crate_name.clone(),
                                path: plain_path(&callee.name),
                            },
                        },
                    };
                    facts.calls.push(Call {
                        caller: FunctionId {
                            module: module.clone(),
                            path: call.owner.path.clone(),
                        },
                        caller_name: plain_path(&call.owner.name),
                        target,
                        at: span(&call.span),
                    });
                }
                Record::Comment(comment) => {
                    // A package's library and binary can share source files.
                    let at = span(&comment.span);
                    if seen_comments.insert((module.clone(), at.clone())) {
                        facts.directives.push(Directive {
                            module: module.clone(),
                            text: comment.text.clone(),
                            at,
                            covers: comment.covers.as_ref().map(span),
                        });
                    }
                }
                Record::Gap(gap) => facts.gaps.push(Gap {
                    module: Some(module.clone()),
                    reason: gap.reason.clone(),
                    at: gap.span.as_ref().map(span),
                }),
            }
        }
    }
    facts
}

/// A file path relative to the project root when it lies inside it.
fn relative(file: &str, root: &Path) -> String {
    Path::new(file)
        .strip_prefix(root)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| file.to_string())
}

#[cfg(test)]
mod tests;
