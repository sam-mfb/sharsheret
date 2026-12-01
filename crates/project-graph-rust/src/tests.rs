use super::*;
use project_graph::{Endpoint, FactKind};
use project_graph_rust_records as r;
use std::cell::RefCell;
use std::path::PathBuf;

/// Stands in for Cargo: answers with the fixture's metadata and fixed records,
/// and remembers how it was asked to compile. `app` is compiled with calls;
/// each package in `bare` is compiled with no records beyond its unit.
struct FakeCargo {
    compiled: RefCell<Vec<(Vec<String>, Vec<String>)>>,
    bare: Vec<&'static str>,
}

fn bare_unit(package: &str) -> Vec<Record> {
    vec![Record::Unit(r::UnitRecord {
        package: package.into(),
        crate_name: package.into(),
        crate_id: format!("{package}-id"),
        crate_types: vec!["lib".into()],
        test: false,
        features: vec![],
        target_triple: "aarch64-unknown-linux-gnu".into(),
        externs: vec![],
    })]
}

impl Cargo for FakeCargo {
    fn metadata(&self, _: &Path) -> Result<String, GraphingError> {
        Ok(include_str!("metadata/fixture.json").to_string())
    }

    fn revision(&self, _: &Path) -> Result<String, GraphingError> {
        Ok("abc+local-changes".into())
    }

    fn compile(
        &self,
        _: &Path,
        args: &[String],
        members: &[String],
    ) -> Result<Vec<Vec<Record>>, GraphingError> {
        self.compiled
            .borrow_mut()
            .push((args.to_vec(), members.to_vec()));
        let def = |crate_name: &str, path: &str| r::Def {
            crate_name: crate_name.into(),
            crate_id: format!("{crate_name}-id"),
            path: path.into(),
            name: format!("{crate_name}{path}"),
        };
        let mut crates: Vec<Vec<Record>> = self.bare.iter().map(|p| bare_unit(p)).collect();
        crates.push(vec![
            Record::Unit(r::UnitRecord {
                package: "app".into(),
                crate_name: "app".into(),
                crate_id: "app-id".into(),
                crate_types: vec!["bin".into()],
                test: false,
                features: vec![],
                target_triple: "aarch64-unknown-linux-gnu".into(),
                externs: vec!["consumer".into()],
            }),
            Record::Item(r::ItemRecord {
                def: def("app", "::main"),
                kind: r::ItemKind::Function,
                exported: false,
                signature: Some("fn()".into()),
                span: None,
                receiver: false,
            }),
            Record::Call(r::CallRecord {
                owner: def("app", "::main"),
                callee: Some(def("clock", "::now")),
                dispatch: r::Dispatch::Direct,
                span: r::Span {
                    file: "app/src/main.rs".into(),
                    lo: 1,
                    hi: 2,
                },
            }),
            Record::Call(r::CallRecord {
                owner: def("app", "::main"),
                callee: Some(def("std", "::mem::take")),
                dispatch: r::Dispatch::Direct,
                span: r::Span {
                    file: "app/src/main.rs".into(),
                    lo: 3,
                    hi: 4,
                },
            }),
        ]);
        Ok(crates)
    }
}

fn grapher() -> RustGrapher<FakeCargo> {
    excluding(&[])
}

fn excluding(crates: &[&str]) -> RustGrapher<FakeCargo> {
    compiling(&["consumer", "supplier"], crates)
}

/// A grapher whose build compiles `app` and the packages in `bare`.
fn compiling(bare: &[&'static str], crates: &[&str]) -> RustGrapher<FakeCargo> {
    RustGrapher::new(
        FakeCargo {
            compiled: RefCell::new(Vec::new()),
            bare: bare.to_vec(),
        },
        RustGrapherSettings {
            excluded: crates.iter().map(|c| c.to_string()).collect(),
        },
    )
}

fn calls_to(graph: &ProjectGraph) -> Vec<&str> {
    graph
        .facts
        .values()
        .filter_map(|f| match (&f.kind, &f.object) {
            (FactKind::Call(_), Endpoint::External(name)) => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

fn selection(target: &str) -> BuildSelection {
    BuildSelection {
        root: PathBuf::from("/work"),
        target: target.into(),
        configuration: "default features".into(),
    }
}

#[test]
fn the_graph_describes_the_selected_build() {
    let grapher = grapher();
    let graph = grapher.build_graph(&selection("app/bin:app")).unwrap();
    assert!(selection("app/bin:app").describes(&graph.build));
    assert_eq!(graph.build.project, "app");
    assert_eq!(graph.build.source_revision, "abc+local-changes");
    assert!(
        graph
            .facts
            .values()
            .any(|f| f.kind == FactKind::Call(project_graph::Dispatch::Direct))
    );
    let compiled = grapher.cargo.compiled.borrow();
    assert_eq!(compiled[0].0, ["-p", "app", "--bin", "app"]);
    assert_eq!(compiled[0].1, ["supplier", "consumer", "app"]);
}

#[test]
fn a_package_outside_the_workspace_is_refused_before_compiling() {
    let grapher = grapher();
    let error = grapher.build_graph(&selection("clock")).unwrap_err();
    assert!(error.message.contains("not a package in this workspace"));
    assert!(grapher.cargo.compiled.borrow().is_empty());
}

#[test]
fn the_pinned_toolchain_is_the_repository_toolchain() {
    let file = include_str!("../../../rust-toolchain.toml");
    assert!(
        file.contains(&format!("channel = \"{PINNED_TOOLCHAIN}\"")),
        "rust-toolchain.toml and PINNED_TOOLCHAIN must name the same version"
    );
}

#[test]
fn a_build_that_produced_no_records_for_the_package_is_an_error() {
    let error = compiling(&[], &[])
        .build_graph(&selection("consumer"))
        .unwrap_err();
    assert!(error.message.contains("no records for `consumer`"));
}

#[test]
fn without_exclusions_a_call_into_the_standard_library_is_a_fact_and_nothing_is_recorded() {
    let graph = grapher().build_graph(&selection("app/bin:app")).unwrap();
    assert_eq!(calls_to(&graph), ["clock::now", "std::mem::take"]);
    assert!(graph.gaps.is_empty(), "{:?}", graph.gaps);
}

#[test]
fn an_excluded_crate_loses_its_routes_and_facts_and_the_graph_says_so() {
    let graph = excluding(&["std", "core"])
        .build_graph(&selection("app/bin:app"))
        .unwrap();
    assert_eq!(calls_to(&graph), ["clock::now"]);
    assert!(
        graph
            .routes
            .values()
            .all(|r| !matches!(&r.origin, Endpoint::External(name) if name.starts_with("std::")))
    );
    assert_eq!(graph.gaps.len(), 1);
    assert_eq!(
        graph.gaps[0].reason,
        "Routes that start in the excluded packages std, core are left out: \
         1 route and 1 fact removed."
    );
}

#[test]
fn an_excluded_crate_matches_by_its_first_segment_with_hyphens_and_underscores_alike() {
    let crates = ["serde".to_string(), "tokio-util".to_string()];
    assert!(in_crates(&crates, "serde::de::Deserialize"));
    assert!(in_crates(&crates, "serde::serde_core::de::Deserialize"));
    assert!(in_crates(&crates, "serde"));
    assert!(in_crates(&crates, "tokio_util::sync::CancellationToken"));
    assert!(in_crates(&crates, "tokio-util"));
    assert!(!in_crates(&crates, "serde_json::Value"));
    assert!(!in_crates(&crates, "clap::serde::Thing"));
}

#[test]
fn the_graph_id_names_the_excluded_crates() {
    let id = |crates: &[&str]| {
        excluding(crates)
            .build_graph(&selection("app/bin:app"))
            .unwrap()
            .id
            .0
    };
    assert_eq!(
        id(&[]),
        "app@abc+local-changes app/bin:app [default features]"
    );
    assert_eq!(
        id(&["std", "core"]),
        "app@abc+local-changes app/bin:app [default features] excluding std,core"
    );
}

#[test]
fn workspace_packages_the_build_does_not_reach_are_gaps_not_modules() {
    let graph = compiling(&["consumer"], &[])
        .build_graph(&selection("app"))
        .unwrap();
    assert_eq!(
        graph
            .modules
            .keys()
            .map(|m| m.0.as_str())
            .collect::<Vec<_>>(),
        ["app", "consumer"]
    );
    let reasons: Vec<&str> = graph.gaps.iter().map(|g| g.reason.as_str()).collect();
    assert_eq!(
        reasons,
        ["Workspace crate `supplier` is left out: the build of `app` does not reach it."]
    );
    assert!(graph.gaps.iter().all(|g| g.unit.is_none()));
}

#[test]
fn several_packages_are_checked_together_and_the_workspace_names_the_project() {
    let grapher = compiling(&["consumer", "supplier"], &[]);
    let graph = grapher.build_graph(&selection("app,consumer")).unwrap();
    assert!(selection("app,consumer").describes(&graph.build));
    assert_eq!(graph.build.project, "work");
    assert_eq!(
        graph
            .modules
            .keys()
            .map(|m| m.0.as_str())
            .collect::<Vec<_>>(),
        ["app", "consumer", "supplier"]
    );
    assert_eq!(graph.units.len(), 3);
    assert!(graph.gaps.is_empty(), "{:?}", graph.gaps);
    let compiled = grapher.cargo.compiled.borrow();
    assert_eq!(compiled.len(), 1, "one Cargo invocation");
    assert_eq!(compiled[0].0, ["-p", "app", "-p", "consumer"]);
}

#[test]
fn a_gap_names_every_selected_package_as_given() {
    let graph = compiling(&["consumer"], &[])
        .build_graph(&selection("consumer,app"))
        .unwrap();
    assert_eq!(
        graph.gaps[0].reason,
        "Workspace crate `supplier` is left out: the build of `consumer`, `app` does not reach it."
    );
}

#[test]
fn each_package_in_a_list_must_be_in_the_workspace_and_produce_records() {
    let grapher = grapher();
    let error = grapher.build_graph(&selection("app,clock")).unwrap_err();
    assert!(error.message.contains("`clock` is not a package"));
    assert!(grapher.cargo.compiled.borrow().is_empty());
    let error = compiling(&["supplier"], &[])
        .build_graph(&selection("app,consumer"))
        .unwrap_err();
    assert!(error.message.contains("no records for `consumer`"));
    let error = grapher
        .build_graph(&selection("app/bin:app,consumer"))
        .unwrap_err();
    assert!(error.message.contains("package names only"));
}
