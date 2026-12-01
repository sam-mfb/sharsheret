//! End-to-end test for a module constructing its own implementation and
//! handing it to a receiver it calls (`app` builds `FakeStore`, implements and
//! uses `store::Store`, hands `FakeStore` to `server`, which passes it
//! unchanged to `worker`). Exercises the recommended evaluator judgments
//! through `graph-evaluation-assembly`, `map-builder::build_map`,
//! `map-web::view`, and the viewer's `traces.js` under Node.

use graph_evaluator_manual::answers::{Answers, Edit, record};
use graph_evaluator_manual::checking::assemble;
use graph_evaluator_manual::workbook::{ByteOffsets, ClusterPlan, PieceId, Presentation, present};
use map_builder::build_map;
use map_web::page;
use project_graph::*;
use project_map::{DependencyId, Review, UseRole};
use std::collections::BTreeMap;
use std::process::Command;

fn graph_with_self_constructed_impl() -> ProjectGraph {
    let module = |name: &str| {
        (
            ModuleId(name.into()),
            Module {
                name: name.into(),
                root: format!("crates/{name}"),
            },
        )
    };
    let unit = |name: &str| {
        (
            UnitId(format!("{name}/lib")),
            BuildUnit {
                module: ModuleId(name.into()),
                target: "lib".into(),
                settings: BTreeMap::new(),
            },
        )
    };
    let item = |id: &str, module: &str, name: &str, kind: ItemKind| {
        (
            ItemId(id.into()),
            Item {
                module: ModuleId(module.into()),
                name: name.into(),
                kind,
                visibility: Visibility::Exported,
                signature: None,
                declaration: None,
            },
        )
    };
    let fact = |id: &str, unit: &str, subject: Endpoint, kind: FactKind, object: Endpoint| {
        (
            FactId(id.into()),
            Fact {
                unit: UnitId(format!("{unit}/lib")),
                subject,
                kind,
                object,
                site: None,
            },
        )
    };
    let it = |id: &str| Endpoint::Item(ItemId(id.into()));
    let route = |origin: Endpoint, hops: Vec<(Endpoint, &str)>| Route {
        use_sites: vec![],
        origin,
        hops: hops
            .into_iter()
            .map(|(to, f)| Hop {
                to,
                facts: vec![FactId(f.into())],
                support: Support::Established,
            })
            .collect(),
        end: RouteEnd::ReachedUse,
    };

    ProjectGraph {
        id: GraphId("self-constructed@1".into()),
        build: Build {
            project: "self-constructed".into(),
            source_revision: "abc".into(),
            target: "app".into(),
            configuration: "default".into(),
        },
        modules: BTreeMap::from([
            module("app"),
            module("server"),
            module("worker"),
            module("store"),
        ]),
        units: BTreeMap::from([unit("app"), unit("server"), unit("worker"), unit("store")]),
        items: BTreeMap::from([
            item("app::main", "app", "main", ItemKind::Function),
            item("app::FakeStore", "app", "FakeStore", ItemKind::Type),
            item("server::new", "server", "new", ItemKind::Function),
            item("worker::run", "worker", "run", ItemKind::Function),
            item("store::Store", "store", "Store", ItemKind::Type),
        ]),
        facts: BTreeMap::from([
            fact(
                "f-impl",
                "app",
                it("app::FakeStore"),
                FactKind::Implements,
                it("store::Store"),
            ),
            fact(
                "f-app-uses-store",
                "app",
                it("app::main"),
                FactKind::TypeReference,
                it("store::Store"),
            ),
            fact(
                "f-app-calls-server",
                "app",
                it("app::main"),
                FactKind::Call(Dispatch::Direct),
                it("server::new"),
            ),
            fact(
                "f-server-calls-worker",
                "server",
                it("server::new"),
                FactKind::Call(Dispatch::Direct),
                it("worker::run"),
            ),
            fact(
                "f-construct",
                "app",
                it("app::main"),
                FactKind::Construct,
                it("app::FakeStore"),
            ),
            fact(
                "f-pass-server",
                "app",
                it("app::main"),
                FactKind::Pass,
                it("server::new"),
            ),
            fact(
                "f-pass-worker",
                "server",
                it("server::new"),
                FactKind::Pass,
                it("worker::run"),
            ),
        ]),
        routes: BTreeMap::from([
            (
                RouteId("r-impl".into()),
                route(it("app::FakeStore"), vec![(it("store::Store"), "f-impl")]),
            ),
            (
                RouteId("r-trait-use".into()),
                route(
                    it("store::Store"),
                    vec![(it("app::main"), "f-app-uses-store")],
                ),
            ),
            (
                RouteId("r-call-server".into()),
                route(
                    it("server::new"),
                    vec![(it("app::main"), "f-app-calls-server")],
                ),
            ),
            (
                RouteId("r-self-2".into()),
                route(
                    it("app::FakeStore"),
                    vec![
                        (it("app::main"), "f-construct"),
                        (it("server::new"), "f-pass-server"),
                    ],
                ),
            ),
            (
                RouteId("r-self-3".into()),
                route(
                    it("app::FakeStore"),
                    vec![
                        (it("app::main"), "f-construct"),
                        (it("server::new"), "f-pass-server"),
                        (it("worker::run"), "f-pass-worker"),
                    ],
                ),
            ),
        ]),
        gaps: vec![],
    }
}

fn apply_all(workbook: &graph_evaluator_manual::workbook::Workbook, edits: Vec<Edit>) -> Answers {
    let mut answers = Answers::new();
    for edit in edits {
        let recorded = record(workbook, &answers, edit).expect("recommended edit succeeds");
        assert!(
            recorded.warnings.is_empty(),
            "unexpected warnings: {:?}",
            recorded.warnings
        );
        answers = recorded.answers;
    }
    answers
}

/// Extracts the embedded map-data JSON from the rendered HTML page.
fn embedded_data(html: &str) -> &str {
    let start =
        html.find(r#"id="map-data">"#).expect("map-data script") + r#"id="map-data">"#.len();
    let end = start + html[start..].find("</script>").expect("closing script");
    &html[start..end]
}

/// Inspects arrows and traces on the actual page data using `traces.js` under Node.
fn inspect_page(html: &str) -> String {
    let data = embedded_data(html);
    let traces_js = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../map-web/src/viewer/traces.js"
    );
    let script = format!(
        r#"
const Traces = require({traces_js:?});
const view = {data};
const appServer = view.edges.find((e) => e.from === "app" && e.to === "server");
console.log("app->server arrows: " + appServer.arrows.map((a) => `${{a.tail}}>${{a.head}}:${{a.roles.join(",")}}`).join(" "));
const serverWorker = view.edges.find((e) => e.from === "server" && e.to === "worker");
console.log("server->worker arrows: " + serverWorker.arrows.map((a) => `${{a.tail}}>${{a.head}}:${{a.roles.join(",")}}`).join(" "));
const arrows = view.edges.flatMap((e) => e.arrows.map((a) => ({{ ...e, roles: a.roles, tail: a.tail, head: a.head }})));
for (const id of ["r-self-2", "r-self-3"]) {{
  const route = view.routes.find((r) => r.id === id);
  const steps = Traces.stepsOf(route);
  const summary = steps.map((step) => {{
    const matched = arrows.filter((a) => Traces.isArrowOf(step, a));
    const ends = matched.map((a) => `${{a.tail}}>${{a.head}}:${{a.roles.join(",")}}`).join("|") || "none";
    return `${{step.from}}>${{step.to}}:${{step.role}}=[${{ends}}]`;
  }}).join(" ");
  console.log(`${{id}}: ${{summary}}`);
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
    String::from_utf8(output.stdout).expect("UTF-8 stdout")
}

#[test]
fn recommended_self_constructed_judgments_draw_forward_wires_arrow_and_trace_cleanly() {
    let graph = graph_with_self_constructed_impl();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    let edits = vec![
        Edit::Judge {
            module: "app".into(),
            concern: "Composes the program and provides FakeStore.".into(),
            kind: "composition".into(),
            cluster: "Program".into(),
            reason: "Builds FakeStore and starts server.".into(),
            cite: vec!["item:app::main".into()],
        },
        Edit::Judge {
            module: "server".into(),
            concern: "Serves requests and delegates to worker.".into(),
            kind: "effect".into(),
            cluster: "Services".into(),
            reason: "Constructs and runs server.".into(),
            cite: vec!["item:server::new".into()],
        },
        Edit::Judge {
            module: "worker".into(),
            concern: "Runs background store work.".into(),
            kind: "effect".into(),
            cluster: "Services".into(),
            reason: "Runs worker.".into(),
            cite: vec!["item:worker::run".into()],
        },
        Edit::Judge {
            module: "store".into(),
            concern: "Defines the Store contract.".into(),
            kind: "contract".into(),
            cluster: "Contracts".into(),
            reason: "Defines Store.".into(),
            cite: vec!["item:store::Store".into()],
        },
        Edit::Clusters(vec![
            "Program".into(),
            "Services".into(),
            "Contracts".into(),
        ]),
        // Builder implements and directly uses the Store trait.
        Edit::Relate {
            piece: PieceId("routes/app+store".into()),
            kind: "implements".into(),
            reason: "app's FakeStore implements store::Store.".into(),
            cite: vec!["route:r-impl".into(), "fact:f-impl".into()],
        },
        Edit::Relate {
            piece: PieceId("routes/app+store".into()),
            kind: "direct-use".into(),
            reason: "app uses store::Store when building FakeStore.".into(),
            cite: vec!["route:r-trait-use".into()],
        },
        // Builder directly calls server::new and wires FakeStore into server.
        Edit::Relate {
            piece: PieceId("routes/app+server".into()),
            kind: "direct-use".into(),
            reason: "app calls server::new.".into(),
            cite: vec!["route:r-call-server".into()],
        },
        Edit::Relate {
            piece: PieceId("routes/app+server".into()),
            kind: "wires".into(),
            reason: "app builds FakeStore and hands it to server.".into(),
            cite: vec!["route:r-self-2".into(), "fact:f-pass-server".into()],
        },
        // Server passes FakeStore on unchanged to worker.
        Edit::Relate {
            piece: PieceId("routes/app+worker".into()),
            kind: "full-injection".into(),
            reason: "server passes FakeStore on unchanged to worker.".into(),
            cite: vec!["route:r-self-3".into()],
        },
    ];

    let answers = apply_all(&workbook, edits);
    let assembled = assemble(&workbook, &answers).expect("clean evaluation");
    assert!(
        assembled.warnings.is_empty(),
        "unexpected warnings: {:?}",
        assembled.warnings
    );

    let built = build_map(&graph, &assembled.evaluation).expect("graph matches");
    assert!(
        built.problems.is_empty(),
        "unexpected build problems: {:?}",
        built.problems
    );

    // Dependency roles in ProjectMap.
    let app_server = DependencyId {
        from: project_map::ModuleId("app".into()),
        to: project_map::ModuleId("server".into()),
    };
    let Review::Judged { judgment, .. } = &built.map.dependencies[&app_server].description else {
        panic!("app -> server should be judged");
    };
    let mut app_server_roles = vec![judgment.role.clone()];
    app_server_roles.extend(judgment.other_roles.iter().cloned());
    assert!(app_server_roles.contains(&UseRole::DirectUse));
    assert!(app_server_roles.contains(&UseRole::Wires));

    let server_worker = DependencyId {
        from: project_map::ModuleId("server".into()),
        to: project_map::ModuleId("worker".into()),
    };
    let Review::Judged { judgment, .. } = &built.map.dependencies[&server_worker].description
    else {
        panic!("server -> worker should be judged");
    };
    assert_eq!(judgment.role, UseRole::FullInjection);

    // Page arrows and viewer tracing: wires points implementer (app) ->
    // receiver (server), while direct-use points server -> app, and every
    // traced step matches its real arrow.
    let html = page(&built.map);
    let report = inspect_page(&html);
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        [
            "app->server arrows: server>app:uses app>server:wires",
            "server->worker arrows: server>worker:injects",
            "r-self-2: app>server:wires=[app>server:wires]",
            "r-self-3: app>server:wires=[app>server:wires] server>worker:injects=[server>worker:injects]",
        ]
    );
}

#[test]
fn self_constructed_route_judged_wires_on_the_route_alone_still_draws_and_traces_forward() {
    let graph = graph_with_self_constructed_impl();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    // Judge r-self-2 as wires without separately citing fact:f-pass-server,
    // exercising map-builder's route_roles first-step rule directly.
    let answers = apply_all(
        &workbook,
        vec![Edit::Relate {
            piece: PieceId("routes/app+server".into()),
            kind: "wires".into(),
            reason: "app builds FakeStore and hands it to server.".into(),
            cite: vec!["route:r-self-2".into()],
        }],
    );
    let assembled = assemble(&workbook, &answers).expect("valid evaluation");
    let built = build_map(&graph, &assembled.evaluation).expect("graph matches");
    assert!(built.problems.is_empty());

    let html = page(&built.map);
    let report = inspect_page(&html);
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[0], "app->server arrows: app>server:wires");
    assert_eq!(lines[2], "r-self-2: app>server:wires=[app>server:wires]");
}

#[test]
fn fact_only_wires_relationship_with_unreviewed_route_still_draws_forward_arrow() {
    let graph = graph_with_self_constructed_impl();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    // Cite only the handoff fact: judges the hop and dependency as Wires while
    // leaving the route itself unreviewed.
    let recorded = record(
        &workbook,
        &Answers::new(),
        Edit::Relate {
            piece: PieceId("routes/app+server".into()),
            kind: "wires".into(),
            reason: "app builds FakeStore and passes it to server.".into(),
            cite: vec!["fact:f-pass-server".into()],
        },
    )
    .expect("fact-only wires relationship is valid");
    let assembled = assemble(&workbook, &recorded.answers).expect("valid evaluation");
    let built = build_map(&graph, &assembled.evaluation).expect("graph matches");
    assert!(built.problems.is_empty());

    let route = &built.map.routes[&project_map::RouteId("r-self-2".into())];
    assert_eq!(route.description, Review::Unreviewed);
    assert_eq!(route.hops[1].role, Some(UseRole::Wires));

    let html = page(&built.map);
    let report = inspect_page(&html);
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[0], "app->server arrows: app>server:wires");
    assert_eq!(lines[2], "r-self-2: app>server:wires=[app>server:wires]");
}

/// The answers, assembled with their warnings, built into a map and its
/// page, as `inspect_page` reports them.
fn adapted(cite: &[&str]) -> (Vec<graph_evaluator_manual::checking::Rule>, String) {
    let graph = graph_with_self_constructed_impl();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let recorded = record(
        &workbook,
        &Answers::new(),
        Edit::Relate {
            piece: PieceId("routes/app+worker".into()),
            kind: "adapted-injection".into(),
            reason: "server adapts FakeStore before worker gets it.".into(),
            cite: cite.iter().map(|c| c.to_string()).collect(),
        },
    )
    .expect("the relationship is valid");
    let assembled = assemble(&workbook, &recorded.answers).expect("valid evaluation");
    let built = build_map(&graph, &assembled.evaluation).expect("graph matches");
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    let rules = assembled.warnings.iter().map(|w| w.rule).collect();
    (rules, inspect_page(&page(&built.map)))
}

#[test]
fn an_adapted_injection_with_no_marked_hop_draws_and_traces_wires_then_full_injection() {
    use graph_evaluator_manual::checking::Rule;
    // app builds FakeStore and hands it to server (sender uses receiver),
    // which passes it to worker. Judged adapted on the route alone, no hop
    // adapts: the first step is wires, drawn app -> server, and the next is
    // full injection. The check warns that the adapting hop is missing.
    let (rules, report) = adapted(&["route:r-self-3"]);
    assert!(rules.contains(&Rule::AdaptingHopMissing), "{rules:?}");
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[0], "app->server arrows: app>server:wires");
    assert_eq!(lines[1], "server->worker arrows: server>worker:injects");
    assert_eq!(
        lines[3],
        "r-self-3: app>server:wires=[app>server:wires] server>worker:injects=[server>worker:injects]"
    );
}

#[test]
fn an_adapted_injection_on_a_route_along_one_dependency_does_not_adapt_without_a_marked_hop() {
    use graph_evaluator_manual::checking::Rule;
    // r-self-2 travels along app -> server alone. Its route-level judgment
    // reaches that dependency only through its steps: wires, not adapted.
    let (rules, report) = adapted(&["route:r-self-2"]);
    assert!(rules.contains(&Rule::AdaptingHopMissing), "{rules:?}");
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[0], "app->server arrows: app>server:wires");
    assert_eq!(lines[2], "r-self-2: app>server:wires=[app>server:wires]");
    // Marking the hop into server makes it the adapting step.
    let (rules, report) = adapted(&["route:r-self-2", "fact:f-pass-server"]);
    assert!(!rules.contains(&Rule::AdaptingHopMissing), "{rules:?}");
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[0], "app->server arrows: app>server:adapts");
    assert_eq!(lines[2], "r-self-2: app>server:adapts=[app>server:adapts]");
}

#[test]
fn only_the_marked_hop_of_an_adapted_injection_is_drawn_and_traced_adapted() {
    use graph_evaluator_manual::checking::Rule;
    let (rules, report) = adapted(&["route:r-self-3", "fact:f-pass-worker"]);
    assert!(!rules.contains(&Rule::AdaptingHopMissing), "{rules:?}");
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines[0], "app->server arrows: app>server:wires");
    assert_eq!(lines[1], "server->worker arrows: server>worker:adapts");
    assert_eq!(
        lines[3],
        "r-self-3: app>server:wires=[app>server:wires] server>worker:adapts=[server>worker:adapts]"
    );
}
