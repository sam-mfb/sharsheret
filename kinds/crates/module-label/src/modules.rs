//! Grouping packages into modules by where label files are.

use crate::ModuleLabel;
use kind_facts::{Package, PackageName};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModuleName(pub String);

impl std::fmt::Display for ModuleName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a module's label file said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelState {
    Labeled(ModuleLabel),
    /// No label file at or above the package.
    Missing,
    /// A label file that cannot be read or understood, and why.
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleEntry {
    /// The directory holding the label file, or for an unlabeled module its
    /// package's directory. Relative to the project root; empty for the root.
    pub dir: String,
    pub label: LabelState,
    pub packages: BTreeSet<PackageName>,
    /// Other modules that one of this module's packages depends on.
    pub dependencies: BTreeSet<ModuleName>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Modules {
    pub modules: BTreeMap<ModuleName, ModuleEntry>,
    pub of_package: BTreeMap<PackageName, ModuleName>,
}

impl Modules {
    pub fn module_of(&self, package: &PackageName) -> Option<&ModuleName> {
        self.of_package.get(package)
    }
}

/// The directories where a label file for a package in `package_dir` may
/// be, nearest first, ending at the project root (`""`).
pub fn label_dirs(package_dir: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    let mut dir = package_dir.trim_matches('/');
    loop {
        dirs.push(dir.to_string());
        if dir.is_empty() {
            break;
        }
        dir = dir.rfind('/').map_or("", |at| &dir[..at]);
    }
    dirs
}

/// Groups `packages` into modules. `labels` holds the label file found in
/// each directory that has one, keyed by directory.
pub fn group(
    packages: &BTreeMap<PackageName, Package>,
    labels: &BTreeMap<String, LabelState>,
) -> Modules {
    // Each package's module, keyed by directory for now.
    let mut dir_of: BTreeMap<&PackageName, (String, bool)> = BTreeMap::new();
    for (name, package) in packages {
        let labeled = label_dirs(&package.dir)
            .into_iter()
            .find(|d| labels.contains_key(d));
        dir_of.insert(
            name,
            match labeled {
                Some(dir) => (dir, true),
                None => (package.dir.clone(), false),
            },
        );
    }
    // Names: the last directory component, or the package for an unlabeled
    // module; the whole directory where two would clash.
    let mut short: BTreeMap<(String, bool), String> = BTreeMap::new();
    for (package, (dir, labeled)) in &dir_of {
        let name = if *labeled {
            match dir.rsplit('/').next() {
                Some(last) if !last.is_empty() => last.to_string(),
                _ => "(root)".to_string(),
            }
        } else {
            package.0.clone()
        };
        short.insert((dir.clone(), *labeled), name);
    }
    let mut counts: BTreeMap<&String, usize> = BTreeMap::new();
    for name in short.values() {
        *counts.entry(name).or_default() += 1;
    }
    let name_of = |key: &(String, bool)| {
        let name = &short[key];
        if counts[name] > 1 && !key.0.is_empty() {
            ModuleName(key.0.clone())
        } else {
            ModuleName(name.clone())
        }
    };

    let mut modules = Modules::default();
    for (package, key) in &dir_of {
        let module = name_of(key);
        modules
            .of_package
            .insert((*package).clone(), module.clone());
        let label = if key.1 {
            labels[&key.0].clone()
        } else {
            LabelState::Missing
        };
        modules
            .modules
            .entry(module)
            .or_insert_with(|| ModuleEntry {
                dir: key.0.clone(),
                label,
                packages: BTreeSet::new(),
                dependencies: BTreeSet::new(),
            })
            .packages
            .insert((*package).clone());
    }
    for (name, package) in packages {
        let module = modules.of_package[name].clone();
        let dependencies: Vec<ModuleName> = package
            .dependencies
            .iter()
            .filter_map(|d| modules.of_package.get(d))
            .filter(|d| **d != module)
            .cloned()
            .collect();
        if let Some(entry) = modules.modules.get_mut(&module) {
            entry.dependencies.extend(dependencies);
        }
    }
    modules
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    fn package(dir: &str, deps: &[&str]) -> Package {
        Package {
            dir: dir.into(),
            dependencies: deps.iter().map(|d| PackageName(d.to_string())).collect(),
        }
    }

    fn labeled(kind: Kind) -> LabelState {
        LabelState::Labeled(ModuleLabel {
            concern: None,
            kind,
            allowed_dependencies: vec![],
            allow_few_dependents: None,
        })
    }

    fn p(name: &str) -> PackageName {
        PackageName(name.into())
    }

    fn m(name: &str) -> ModuleName {
        ModuleName(name.into())
    }

    #[test]
    fn label_dirs_run_from_the_package_up_to_the_root() {
        assert_eq!(
            label_dirs("crates/facts/driver"),
            vec!["crates/facts/driver", "crates/facts", "crates", ""]
        );
        assert_eq!(label_dirs(""), vec![""]);
    }

    #[test]
    fn packages_join_the_module_of_the_nearest_label_file() {
        let packages = BTreeMap::from([
            (p("facts"), package("crates/facts", &["records", "calc"])),
            (p("records"), package("crates/facts/records", &[])),
            (p("driver"), package("crates/facts/driver", &["records"])),
            (p("calc"), package("crates/calc", &[])),
            (p("inner"), package("crates/calc/inner", &[])),
            (p("loose"), package("tools/loose", &["facts"])),
        ]);
        let labels = BTreeMap::from([
            ("crates/facts".to_string(), labeled(Kind::Effect)),
            ("crates/calc".to_string(), labeled(Kind::Logic)),
            (
                "crates/calc/inner".to_string(),
                LabelState::Invalid("bad".into()),
            ),
        ]);
        let modules = group(&packages, &labels);
        assert_eq!(
            modules.modules.keys().cloned().collect::<Vec<_>>(),
            vec![m("calc"), m("facts"), m("inner"), m("loose")]
        );
        let facts = &modules.modules[&m("facts")];
        assert_eq!(facts.dir, "crates/facts");
        assert_eq!(
            facts.packages,
            BTreeSet::from([p("driver"), p("facts"), p("records")])
        );
        assert_eq!(
            facts.dependencies,
            BTreeSet::from([m("calc")]),
            "dependencies inside a module drop out"
        );
        assert_eq!(
            modules.modules[&m("inner")].label,
            LabelState::Invalid("bad".into())
        );
        let loose = &modules.modules[&m("loose")];
        assert_eq!(loose.label, LabelState::Missing);
        assert_eq!(loose.dependencies, BTreeSet::from([m("facts")]));
        assert_eq!(modules.module_of(&p("records")), Some(&m("facts")));
    }

    #[test]
    fn clashing_names_use_the_whole_directory() {
        let packages = BTreeMap::from([
            (p("a"), package("one/core", &[])),
            (p("b"), package("two/core", &[])),
            (p("core"), package("three", &[])),
            (p("top"), package("", &[])),
        ]);
        let labels = BTreeMap::from([
            ("one/core".to_string(), labeled(Kind::Logic)),
            ("two/core".to_string(), labeled(Kind::Logic)),
            ("".to_string(), labeled(Kind::Composition)),
        ]);
        let modules = group(&packages, &labels);
        assert_eq!(
            modules.modules.keys().cloned().collect::<Vec<_>>(),
            vec![m("(root)"), m("one/core"), m("two/core")],
            "the root label claims every package not under a nearer one"
        );
        assert_eq!(
            modules.modules[&m("(root)")].packages,
            BTreeSet::from([p("core"), p("top")])
        );
    }
}
