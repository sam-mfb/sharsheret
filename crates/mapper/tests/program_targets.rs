//! End-to-end regressions from `ProjectGraph` through `map_builder::build_map`
//! and `map_web::page` for marking programs only when the map records a binary
//! target, and treating missing build-unit evidence as not known to be a
//! program rather than guessing from a bare target package name.

use graph_evaluator::{
    ClusterName, Clusters, Decision, GraphEvaluation, ModuleJudgment, ModuleKind,
};
use map_builder::build_map;
use map_web::page;
use project_graph::*;
use std::collections::BTreeMap;
use std::process::Command;

fn module_entry(name: &str) -> (ModuleId, Module) {
    (
        ModuleId(name.into()),
        Module {
            name: name.into(),
            root: format!("crates/{name}"),
        },
    )
}

fn unit_entry(id: &str, module: &str, target: &str) -> (UnitId, BuildUnit) {
    (
        UnitId(id.into()),
        BuildUnit {
            module: ModuleId(module.into()),
            target: target.into(),
            settings: BTreeMap::new(),
        },
    )
}

fn eval_composition(graph: &ProjectGraph, names: &[&str]) -> GraphEvaluation {
    GraphEvaluation {
        graph: graph.id.clone(),
        clusters: Clusters::new(vec![ClusterName("Program".into())]).unwrap(),
        modules: names
            .iter()
            .map(|name| {
                (
                    ModuleId((*name).into()),
                    Decision::Judged {
                        judgment: ModuleJudgment {
                            concern: format!("{name} composes modules."),
                            kind: ModuleKind::Composition,
                            cluster: ClusterName("Program".into()),
                        },
                        reason: "Composes modules.".into(),
                        evidence: vec![],
                    },
                )
            })
            .collect(),
        relationships: vec![],
        set_aside: BTreeMap::new(),
    }
}

/// Extracts `(name, program, subtitle)` for every crate rendered into `html`
/// using the page's embedded JSON and `viewer.js`'s `subtitle()` logic.
fn inspect_programs(html: &str) -> Vec<(String, bool, String)> {
    let start =
        html.find(r#"id="map-data">"#).expect("map-data script") + r#"id="map-data">"#.len();
    let end = start + html[start..].find("</script>").expect("closing script");
    let data = &html[start..end];
    let viewer_js = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../map-web/src/viewer/viewer.js"
    );
    let script = format!(
        r#"
const fs = require("fs");
const viewer = fs.readFileSync({viewer_js:?}, "utf8");
const start = viewer.indexOf("function subtitle(c)");
const end = viewer.indexOf("\n  }}", start) + "\n  }}".length;
const STATUS_TAGS = {{ addition: "new", update: "update", removal: "remove" }};
const markOf = (status) => (status !== "observed" ? status : null);
eval(viewer.slice(start, end));
const view = {data};
for (const c of view.crates) {{
  console.log(`${{c.name}}|${{c.program}}|${{subtitle(c)}}`);
}}
"#
    );
    let output = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("node runs");
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8 stdout")
        .lines()
        .map(|line| {
            let mut parts = line.splitn(3, '|');
            (
                parts.next().unwrap().to_string(),
                parts.next().unwrap() == "true",
                parts.next().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn bare_target_library_with_no_facts_is_not_marked_as_a_program() {
    // Reproduces the reviewer finding: bare target `app` with only `app/lib:app`
    // in `ProjectGraph::units` and no facts/routes/gaps. `build_map` produces
    // no build-unit evidence; missing evidence must stay "not a program".
    let graph = ProjectGraph {
        id: GraphId("lib-no-facts@1".into()),
        build: Build {
            project: "lib-no-facts".into(),
            source_revision: "abc".into(),
            target: "app".into(),
            configuration: "default features".into(),
        },
        modules: BTreeMap::from([module_entry("app")]),
        units: BTreeMap::from([unit_entry("app/lib:app", "app", "lib:app")]),
        items: BTreeMap::new(),
        facts: BTreeMap::new(),
        routes: BTreeMap::new(),
        gaps: vec![],
    };
    let evaluation = eval_composition(&graph, &["app"]);
    let built = build_map(&graph, &evaluation).expect("graph matches");
    assert!(built.problems.is_empty(), "{:?}", built.problems);

    let crates = inspect_programs(&page(&built.map));
    assert_eq!(crates, vec![("app".into(), false, "composition".into())]);
}

#[test]
fn empty_binary_alongside_library_facts_stays_not_a_program_under_current_contract() {
    // Inverse case: `app` builds both an empty `app/bin:app` (zero facts) and
    // `app/lib:app` (whose facts survive into `ProjectMap::evidence`). Because
    // `ProjectMap` keeps only build units attached to evidence/gaps and we do
    // not guess from a bare target name, `app` shows as not a program
    // (`program: false`, subtitle `"composition"`) rather than a wrong label.
    let graph = ProjectGraph {
        id: GraphId("empty-bin-plus-lib@1".into()),
        build: Build {
            project: "empty-bin-plus-lib".into(),
            source_revision: "abc".into(),
            target: "app".into(),
            configuration: "default features".into(),
        },
        modules: BTreeMap::from([module_entry("app"), module_entry("core")]),
        units: BTreeMap::from([
            unit_entry("app/bin:app", "app", "bin:app"),
            unit_entry("app/lib:app", "app", "lib:app"),
            unit_entry("core/lib:core", "core", "lib:core"),
        ]),
        items: BTreeMap::new(),
        facts: BTreeMap::from([(
            FactId("f-lib-dep".into()),
            Fact {
                unit: UnitId("app/lib:app".into()),
                subject: Endpoint::Module(ModuleId("app".into())),
                kind: FactKind::DeclaredDependency,
                object: Endpoint::Module(ModuleId("core".into())),
                site: None,
            },
        )]),
        routes: BTreeMap::new(),
        gaps: vec![],
    };
    let evaluation = eval_composition(&graph, &["app", "core"]);
    let built = build_map(&graph, &evaluation).expect("graph matches");
    assert!(built.problems.is_empty(), "{:?}", built.problems);

    let crates = inspect_programs(&page(&built.map));
    assert_eq!(
        crates,
        vec![
            ("app".into(), false, "composition".into()),
            ("core".into(), false, "composition".into()),
        ]
    );
}

#[test]
fn multi_target_build_marks_only_binaries_as_programs_and_keeps_composition_libraries_plain() {
    // `app` and `cli` have binary build units with surviving facts; `server` is
    // a composition library (`server/lib:server`). Only `app` and `cli` get
    // `program: true` and `"program · composition"`.
    let graph = ProjectGraph {
        id: GraphId("multi-bin@1".into()),
        build: Build {
            project: "multi-bin".into(),
            source_revision: "abc".into(),
            target: "app,cli".into(),
            configuration: "default features".into(),
        },
        modules: BTreeMap::from([
            module_entry("app"),
            module_entry("cli"),
            module_entry("server"),
        ]),
        units: BTreeMap::from([
            unit_entry("app/bin:app", "app", "bin:app"),
            unit_entry("app/lib:app", "app", "lib:app"),
            unit_entry("cli/bin:cli", "cli", "bin:cli"),
            unit_entry("server/lib:server", "server", "lib:server"),
        ]),
        items: BTreeMap::new(),
        facts: BTreeMap::from([
            (
                FactId("f-app-bin".into()),
                Fact {
                    unit: UnitId("app/bin:app".into()),
                    subject: Endpoint::Module(ModuleId("app".into())),
                    kind: FactKind::DeclaredDependency,
                    object: Endpoint::Module(ModuleId("server".into())),
                    site: None,
                },
            ),
            (
                FactId("f-cli-bin".into()),
                Fact {
                    unit: UnitId("cli/bin:cli".into()),
                    subject: Endpoint::Module(ModuleId("cli".into())),
                    kind: FactKind::DeclaredDependency,
                    object: Endpoint::Module(ModuleId("server".into())),
                    site: None,
                },
            ),
            (
                FactId("f-server-lib".into()),
                Fact {
                    unit: UnitId("server/lib:server".into()),
                    subject: Endpoint::Module(ModuleId("server".into())),
                    kind: FactKind::DeclaredDependency,
                    object: Endpoint::External("tokio".into()),
                    site: None,
                },
            ),
        ]),
        routes: BTreeMap::new(),
        gaps: vec![],
    };
    let evaluation = eval_composition(&graph, &["app", "cli", "server"]);
    let built = build_map(&graph, &evaluation).expect("graph matches");
    assert!(built.problems.is_empty(), "{:?}", built.problems);

    let crates = inspect_programs(&page(&built.map));
    assert_eq!(
        crates,
        vec![
            ("app".into(), true, "program · composition".into()),
            ("cli".into(), true, "program · composition".into()),
            ("server".into(), false, "composition".into()),
        ]
    );
}
