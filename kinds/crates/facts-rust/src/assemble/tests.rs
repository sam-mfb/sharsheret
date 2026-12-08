use super::*;
use facts_rust_records::{BodyRecord, CallRecord, CommentRecord, Def, GapRecord, Unit};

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
    workspace(&[METADATA.to_string()], Path::new("/p")).unwrap()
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
fn workspace_members_become_packages_with_their_normal_dependencies() {
    let w = ws();
    assert_eq!(w.packages.len(), 2);
    let app = &w.packages["app"];
    assert_eq!(app.dir, "crates/app");
    assert_eq!(
        app.dependencies,
        BTreeSet::from([PackageName("clock-core".into())])
    );
    assert_eq!(w.crates["clock_core"], "clock-core");
    assert_eq!(
        w.outside_versions["serde"],
        BTreeSet::from(["1.0.1".to_string()])
    );
    assert!(!w.outside_versions.contains_key("build_script_build"));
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
                    package: PackageName("clock-core".into()),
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
            package: PackageName("app".into()),
            path: "::main".into()
        }
    );
    assert_eq!(facts.calls[0].at.file, "crates/app/src/main.rs");
    assert_eq!(facts.outside_versions["serde"], "1.0.1");
}

#[test]
fn comments_become_directives_once_per_package_and_gaps_are_kept() {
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
    assert_eq!(facts.gaps[0].package, Some(PackageName("app".into())));
}

#[test]
fn bodies_are_kept_once_per_package() {
    let body = Record::Body(BodyRecord {
        name: "app::run".into(),
        span: rspan("/p/crates/app/src/lib.rs", 3),
        logic: vec![rspan("/p/crates/app/src/lib.rs", 4)],
    });
    let facts = facts(
        ws(),
        vec![
            vec![unit("app", "app"), body.clone()],
            vec![unit("app", "app_bin"), body],
        ],
        Path::new("/p"),
    );
    assert_eq!(facts.bodies.len(), 1);
    assert_eq!(facts.bodies[0].package, PackageName("app".into()));
    assert_eq!(facts.bodies[0].name, "app::run");
    assert_eq!(facts.bodies[0].at.file, "crates/app/src/lib.rs");
    assert_eq!(facts.bodies[0].logic.len(), 1);
    assert_eq!(facts.bodies[0].logic[0].file, "crates/app/src/lib.rs");
}

#[test]
fn records_without_a_unit_are_a_gap() {
    let facts = facts(ws(), vec![vec![]], Path::new("/p"));
    assert_eq!(facts.gaps.len(), 1);
}

#[test]
fn a_member_of_any_checked_workspace_is_project_code() {
    // A second workspace whose member uses clock-core by path. There,
    // clock-core is not a member, but it is one of the first workspace.
    let second = r#"{
      "workspace_members": ["path+file:///p/tools/driver#0.1.0"],
      "packages": [
        {"id": "path+file:///p/tools/driver#0.1.0", "name": "driver", "version": "0.1.0",
         "manifest_path": "/p/tools/driver/Cargo.toml",
         "targets": [{"name": "the-driver", "kind": ["bin"]}],
         "dependencies": [{"name": "clock-core", "kind": null, "path": "/p/crates/clock-core"}]},
        {"id": "path+file:///p/crates/clock-core#0.1.0", "name": "clock-core", "version": "0.1.0",
         "manifest_path": "/p/crates/clock-core/Cargo.toml",
         "targets": [{"name": "clock_core", "kind": ["lib"]}],
         "dependencies": []}
      ]
    }"#;
    let w = workspace(&[METADATA.to_string(), second.to_string()], Path::new("/p")).unwrap();
    assert_eq!(w.packages.len(), 3);
    assert_eq!(w.packages["driver"].dir, "tools/driver");
    assert_eq!(
        w.packages["driver"].dependencies,
        BTreeSet::from([PackageName("clock-core".into())])
    );
    assert_eq!(w.crates["the_driver"], "driver");
    assert!(!w.outside_versions.contains_key("clock_core"));
}
