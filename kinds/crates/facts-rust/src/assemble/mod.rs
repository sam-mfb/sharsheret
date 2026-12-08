//! Assembling facts from Cargo's metadata and the driver's records.

use crate::names::plain_path;
use facts_rust_records::{self as r, Dispatch, Record};
use kind_facts::{
    Body, Call, CallTarget, Directive, FunctionId, Gap, Package, PackageName, ProjectFacts, Span,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The project's packages as `cargo metadata` describes them, across every
/// checked workspace.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Workspace {
    /// Package name to package.
    pub packages: BTreeMap<String, Package>,
    /// Crate name of each project target to its package.
    pub crates: BTreeMap<String, String>,
    /// Crate name of each outside library to its versions.
    pub outside_versions: BTreeMap<String, BTreeSet<String>>,
}

/// Reads `cargo metadata --format-version 1` output for each workspace of
/// the project at `root`. A package that is a member of any of them is
/// project code; every other package is outside.
pub fn workspace(metadata: &[String], root: &Path) -> Result<Workspace, String> {
    let values: Vec<Value> = metadata
        .iter()
        .map(|m| serde_json::from_str(m).map_err(|e| format!("cargo metadata output: {e}")))
        .collect::<Result<_, _>>()?;
    let mut members: BTreeSet<&str> = BTreeSet::new();
    let mut packages: Vec<&Value> = Vec::new();
    for value in &values {
        members.extend(
            value["workspace_members"]
                .as_array()
                .ok_or("cargo metadata has no workspace_members")?
                .iter()
                .filter_map(Value::as_str),
        );
        packages.extend(
            value["packages"]
                .as_array()
                .ok_or("cargo metadata has no packages")?
                .iter(),
        );
    }
    let is_member = |p: &Value| p["id"].as_str().is_some_and(|id| members.contains(id));
    let member_names: BTreeSet<&str> = packages
        .iter()
        .filter(|p| is_member(p))
        .filter_map(|p| p["name"].as_str())
        .collect();
    let mut workspace = Workspace::default();
    for package in packages {
        let name = package["name"].as_str().ok_or("a package has no name")?;
        let targets = package["targets"].as_array().cloned().unwrap_or_default();
        if !is_member(package) {
            let version = package["version"].as_str().unwrap_or("?");
            for target in &targets {
                let kinds = target["kind"].as_array().cloned().unwrap_or_default();
                if kinds
                    .iter()
                    .any(|k| matches!(k.as_str(), Some("lib" | "rlib" | "proc-macro")))
                {
                    let crate_name = target["name"].as_str().unwrap_or(name).replace('-', "_");
                    workspace
                        .outside_versions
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
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join("/");
        let dependencies = package["dependencies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|d| d["kind"].is_null())
            .filter_map(|d| d["name"].as_str())
            .filter(|d| member_names.contains(d))
            .map(|d| PackageName(d.to_string()))
            .collect();
        workspace
            .packages
            .insert(name.to_string(), Package { dir, dependencies });
    }
    Ok(workspace)
}

/// Builds the facts from the workspace and each compiled crate's records.
pub fn facts(workspace: Workspace, crates: Vec<Vec<Record>>, root: &Path) -> ProjectFacts {
    let mut facts = ProjectFacts {
        packages: workspace
            .packages
            .iter()
            .map(|(name, package)| (PackageName(name.clone()), package.clone()))
            .collect(),
        outside_versions: workspace
            .outside_versions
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
    let package_of = |crate_name: &str| {
        workspace
            .crates
            .get(crate_name)
            .map(|p| PackageName(p.clone()))
    };
    // A package's library and binary can share source files.
    let mut seen_comments = BTreeSet::new();
    let mut seen_bodies = BTreeSet::new();
    for records in crates {
        let Some(Record::Unit(unit)) = records.first() else {
            facts.gaps.push(Gap {
                package: None,
                reason: "a crate's records have no unit record".into(),
                at: None,
            });
            continue;
        };
        let package = PackageName(unit.package.clone());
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
                        (Some(callee), _) => match package_of(&callee.crate_name) {
                            Some(callee_package) => CallTarget::Project {
                                function: FunctionId {
                                    package: callee_package,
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
                            package: package.clone(),
                            path: call.owner.path.clone(),
                        },
                        caller_name: plain_path(&call.owner.name),
                        target,
                        at: span(&call.span),
                    });
                }
                Record::Comment(comment) => {
                    let at = span(&comment.span);
                    if seen_comments.insert((package.clone(), at.clone())) {
                        facts.directives.push(Directive {
                            package: package.clone(),
                            text: comment.text.clone(),
                            at,
                            covers: comment.covers.as_ref().map(span),
                        });
                    }
                }
                Record::Body(body) => {
                    let at = span(&body.span);
                    if seen_bodies.insert((package.clone(), at.clone())) {
                        facts.bodies.push(Body {
                            package: package.clone(),
                            name: body.name.clone(),
                            at,
                            logic: body.logic.iter().map(span).collect(),
                        });
                    }
                }
                Record::Gap(gap) => facts.gaps.push(Gap {
                    package: Some(package.clone()),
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
