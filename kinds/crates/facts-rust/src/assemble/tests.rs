use super::*;
use facts_rust_records::{CallRecord, CommentRecord, Def, GapRecord, Unit};

const METADATA: &str = r#"{
  "workspace_members": ["path+file:///p/crates/app#0.1.0", "path+file:///p/crates/clock-core#0.1.0"],
  "packages": [
    {"id": "path+file:///p/crates/app#0.1.0", "name": "app", "version": "0.1.0",
     "manifest_path": "/p/crates/app/Cargo.toml",
     "targets": [{"name": "app", "kind": ["bin"]}],
     "dependencies": [
       {"name": "clock-core", "kind": null, "path": "/p/crates/clock-core"},
       {"name": "serde", "kind": null},
       {"name": "clock-core", "kind": "dev"}
     ]},
    {"id": "path+file:///p/crates/clock-core#0.1.0", "name": "clock-core", "version": "0.1.0",
     "manifest_path": "/p/crates/clock-core/Cargo.toml",
     "targets": [{"name": "clock_core", "kind": ["lib"]}],
     "dependencies": []},
    {"id": "registry+x#serde@1.0.1", "name": "serde", "version": "1.0.1",
     "manifest_path": "/r/serde/Cargo.toml",
     "targets": [{"name": "serde", "kind": ["lib"]}, {"name": "build-script-build", "kind": ["custom-build"]}],
     "dependencies": []}
  ]
}"#;

fn ws() -> Workspace {
    workspace(METADATA, Path::new("/p")).unwrap()
}

fn def(crate_name: &str, path: &str, name: &str) -> Def {
    Def {
        crate_name: crate_name.into(),
        path: path.into(),
        name: name.into(),
    }
}

fn rspan(file: &str, lo: usize) -> r::Span {
    r::Span {
        file: file.into(),
        lo,
        hi: lo + 1,
        line: 1,
        column: 1,
    }
}

fn unit(package: &str, crate_name: &str) -> Record {
    Record::Unit(Unit {
        crate_name: crate_name.into(),
        package: package.into(),
        test: false,
    })
}

fn call(callee: Option<Def>, dispatch: Dispatch) -> Record {
    Record::Call(CallRecord {
        owner: def("app", "::main", "main"),
        callee,
        dispatch,
        span: rspan("/p/crates/app/src/main.rs", 3),
    })
}

#[test]
fn workspace_members_become_modules_with_their_normal_dependencies() {
    let w = ws();
    assert_eq!(w.modules.len(), 2);
    let app = &w.modules["app"];
    assert_eq!(app.dir, "crates/app");
    assert_eq!(
        app.dependencies,
        BTreeSet::from([ModuleName("clock-core".into())])
    );
    assert_eq!(w.crates["clock_core"], "clock-core");
    assert_eq!(
        w.package_versions["serde"],
        BTreeSet::from(["1.0.1".to_string()])
    );
    assert!(!w.package_versions.contains_key("build_script_build"));
}

#[test]
fn calls_are_sorted_into_project_external_injected_and_foreign() {
    let facts = facts(
        ws(),
        vec![vec![
            unit("app", "app"),
            call(
                Some(def("clock_core", "::now", "clock_core::now")),
                Dispatch::Direct,
            ),
            call(
                Some(def("std", "::fs::read", "std::fs::read::<P>")),
                Dispatch::Direct,
            ),
            call(
                Some(def("core", "::x", "<T as core::fmt::Display>::fmt")),
                Dispatch::Contract,
            ),
            call(None, Dispatch::Indirect),
            call(
                Some(def("app", "::ffi::strlen", "ffi::strlen")),
                Dispatch::Foreign,
            ),
        ]],
        Path::new("/p"),
    );
    let targets: Vec<&CallTarget> = facts.calls.iter().map(|c| &c.target).collect();
    assert_eq!(
        targets,
        vec![
            &CallTarget::Project {
                function: FunctionId {
                    module: ModuleName("clock-core".into()),
                    path: "::now".into()
                },
                name: "clock_core::now".into(),
            },
            &CallTarget::External {
                package: "std".into(),
                path: "std::fs::read".into()
            },
            &CallTarget::Injected,
            &CallTarget::Injected,
            &CallTarget::Foreign {
                path: "ffi::strlen".into()
            },
        ]
    );
    assert_eq!(
        facts.calls[0].caller,
        FunctionId {
            module: ModuleName("app".into()),
            path: "::main".into()
        }
    );
    assert_eq!(facts.calls[0].at.file, "crates/app/src/main.rs");
    assert_eq!(facts.package_versions["serde"], "1.0.1");
}

#[test]
fn comments_become_directives_once_per_module_and_gaps_are_kept() {
    let comment = Record::Comment(CommentRecord {
        text: "sst-allow(effect): x".into(),
        span: rspan("crates/app/src/lib.rs", 1),
        covers: Some(rspan("crates/app/src/lib.rs", 5)),
    });
    let gap = Record::Gap(GapRecord {
        reason: "no body".into(),
        span: None,
    });
    let facts = facts(
        ws(),
        vec![
            vec![unit("app", "app"), comment.clone(), gap],
            vec![unit("app", "app_bin"), comment],
        ],
        Path::new("/p"),
    );
    assert_eq!(facts.directives.len(), 1);
    assert_eq!(facts.directives[0].covers.as_ref().unwrap().lo, 5);
    assert_eq!(facts.gaps.len(), 1);
    assert_eq!(facts.gaps[0].module, Some(ModuleName("app".into())));
}

#[test]
fn records_without_a_unit_are_a_gap() {
    let facts = facts(ws(), vec![vec![]], Path::new("/p"));
    assert_eq!(facts.gaps.len(), 1);
}
