//! End-to-end tests for the wire-then-adapt pattern and the user-vs-matchmaker
//! rule documented in `RELATIONSHIP_KINDS` and `docs/architecture/decisions.md`:
//! `claude` defines concrete `Claude` (no trait), `app` wires `Claude` in (and
//! optionally also uses it directly), wraps it in its own `ClaudeCommand`, and
//! passes that adapter to `runner`, which passes it unchanged to `worker`.

use graph_evaluator_manual::answers::{Answers, Edit, record};
use graph_evaluator_manual::checking::assemble;
use graph_evaluator_manual::workbook::{ByteOffsets, ClusterPlan, PieceId, Presentation, present};
use map_builder::build_map;
use map_web::page;
use project_graph::*;
use project_map::{DependencyId, Review, UseRole};
use std::collections::BTreeMap;
use std::process::Command;

fn graph_with_wire_then_adapt() -> ProjectGraph {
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
        id: GraphId("wire-then-adapt@1".into()),
        build: Build {
            project: "wire-then-adapt".into(),
            source_revision: "abc".into(),
            target: "app".into(),
            configuration: "default".into(),
        },
        modules: BTreeMap::from([
            module("app"),
            module("claude"),
            module("runner"),
            module("worker"),
        ]),
        units: BTreeMap::from([unit("app"), unit("claude"), unit("runner"), unit("worker")]),
        items: BTreeMap::from([
            item("app::main", "app", "main", ItemKind::Function),
            item("app::ClaudeCommand", "app", "ClaudeCommand", ItemKind::Type),
            item("claude::Claude", "claude", "Claude", ItemKind::Type),
            item("claude::new", "claude", "new", ItemKind::Function),
            item("claude::ping", "claude", "ping", ItemKind::Function),
            item("runner::start", "runner", "start", ItemKind::Function),
            item("worker::exec", "worker", "exec", ItemKind::Function),
        ]),
        facts: BTreeMap::from([
            fact(
                "f-app-calls-claude",
                "app",
                it("app::main"),
                FactKind::Call(Dispatch::Direct),
                it("claude::new"),
            ),
            fact(
                "f-app-calls-ping",
                "app",
                it("app::main"),
                FactKind::Call(Dispatch::Direct),
                it("claude::ping"),
            ),
            fact(
                "f-app-calls-runner",
                "app",
                it("app::main"),
                FactKind::Call(Dispatch::Direct),
                it("runner::start"),
            ),
            fact(
                "f-runner-calls-worker",
                "runner",
                it("runner::start"),
                FactKind::Call(Dispatch::Direct),
                it("worker::exec"),
            ),
            fact(
                "f-claude-construct",
                "claude",
                it("claude::new"),
                FactKind::Construct,
                it("claude::Claude"),
            ),
            fact(
                "f-claude-return",
                "app",
                it("claude::new"),
                FactKind::Return,
                it("app::main"),
            ),
            fact(
                "f-adapter-construct",
                "app",
                it("app::main"),
                FactKind::Construct,
                it("app::ClaudeCommand"),
            ),
            fact(
                "f-pass-runner",
                "app",
                it("app::main"),
                FactKind::Pass,
                it("runner::start"),
            ),
            fact(
                "f-pass-worker",
                "runner",
                it("runner::start"),
                FactKind::Pass,
                it("worker::exec"),
            ),
        ]),
        routes: BTreeMap::from([
            (
                RouteId("r-wire-claude".into()),
                route(
                    it("claude::Claude"),
                    vec![
                        (it("claude::new"), "f-claude-construct"),
                        (it("app::main"), "f-claude-return"),
                    ],
                ),
            ),
            (
                RouteId("r-use-claude".into()),
                route(
                    it("claude::ping"),
                    vec![(it("app::main"), "f-app-calls-ping")],
                ),
            ),
            (
                RouteId("r-adapt-2".into()),
                route(
                    it("app::ClaudeCommand"),
                    vec![
                        (it("app::main"), "f-adapter-construct"),
                        (it("runner::start"), "f-pass-runner"),
                    ],
                ),
            ),
            (
                RouteId("r-adapt-3".into()),
                route(
                    it("app::ClaudeCommand"),
                    vec![
                        (it("app::main"), "f-adapter-construct"),
                        (it("runner::start"), "f-pass-runner"),
                        (it("worker::exec"), "f-pass-worker"),
                    ],
                ),
            ),
            (
                RouteId("r-single".into()),
                route(
                    it("claude::Claude"),
                    vec![
                        (it("claude::new"), "f-claude-construct"),
                        (it("app::main"), "f-claude-return"),
                        (it("runner::start"), "f-pass-runner"),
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

fn embedded_data(html: &str) -> &str {
    let start =
        html.find(r#"id="map-data">"#).expect("map-data script") + r#"id="map-data">"#.len();
    let end = start + html[start..].find("</script>").expect("closing script");
    &html[start..end]
}

fn inspect_page(html: &str, route_ids: &[&str]) -> String {
    let data = embedded_data(html);
    let traces_js = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../map-web/src/viewer/traces.js"
    );
    let ids_js = format!("{route_ids:?}");
    let script = format!(
        r#"
const Traces = require({traces_js:?});
const view = {data};
for (const [from, to] of [["app", "claude"], ["app", "runner"], ["runner", "worker"]]) {{
  const edge = view.edges.find((e) => e.from === from && e.to === to);
  console.log(`${{from}}->${{to}} arrows: ` + edge.arrows.map((a) => `${{a.tail}}>${{a.head}}:${{a.roles.join(",")}}`).join(" "));
}}
const arrows = view.edges.flatMap((e) => e.arrows.map((a) => ({{ ...e, roles: a.roles, tail: a.tail, head: a.head }})));
for (const id of {ids_js}) {{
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
fn wire_then_adapt_two_routes_with_marked_hop_and_both_user_and_matchmaker_roles() {
    let graph = graph_with_wire_then_adapt();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    let answers = apply_all(
        &workbook,
        vec![
            Edit::Relate {
                piece: PieceId("routes/app+claude".into()),
                kind: "wires".into(),
                reason: "app wires concrete Claude from claude to wrap in ClaudeCommand.".into(),
                cite: vec!["route:r-wire-claude".into()],
            },
            Edit::Relate {
                piece: PieceId("routes/app+claude".into()),
                kind: "direct-use".into(),
                reason: "app also calls claude::ping directly for its own work.".into(),
                cite: vec!["route:r-use-claude".into()],
            },
            Edit::Relate {
                piece: PieceId("routes/app+runner".into()),
                kind: "adapted-injection".into(),
                reason: "app wraps Claude in ClaudeCommand and injects it into runner.".into(),
                cite: vec![
                    "route:r-adapt-2".into(),
                    "route:r-adapt-3".into(),
                    "fact:f-pass-runner".into(),
                ],
            },
        ],
    );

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

    let dep_roles = |from: &str, to: &str| {
        let id = DependencyId {
            from: project_map::ModuleId(from.into()),
            to: project_map::ModuleId(to.into()),
        };
        let Review::Judged { judgment, .. } = &built.map.dependencies[&id].description else {
            panic!("{from} -> {to} should be judged");
        };
        let mut roles = vec![judgment.role.clone()];
        roles.extend(judgment.other_roles.iter().cloned());
        roles
    };

    let app_claude = dep_roles("app", "claude");
    assert!(app_claude.contains(&UseRole::Wires), "{app_claude:?}");
    assert!(app_claude.contains(&UseRole::DirectUse), "{app_claude:?}");
    assert_eq!(dep_roles("app", "runner"), vec![UseRole::AdaptedInjection]);
    assert_eq!(dep_roles("runner", "worker"), vec![UseRole::FullInjection]);

    let report = inspect_page(
        &page(&built.map),
        &["r-wire-claude", "r-adapt-2", "r-adapt-3"],
    );
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        [
            "app->claude arrows: claude>app:uses claude>app:wires",
            "app->runner arrows: app>runner:adapts",
            "runner->worker arrows: runner>worker:injects",
            "r-wire-claude: claude>app:wires=[claude>app:wires]",
            "r-adapt-2: app>runner:adapts=[app>runner:adapts]",
            "r-adapt-3: app>runner:adapts=[app>runner:adapts] runner>worker:injects=[runner>worker:injects]",
        ]
    );
}

#[test]
fn wire_then_adapt_single_route_gives_wires_then_adapted_injection() {
    let graph = graph_with_wire_then_adapt();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    let answers = apply_all(
        &workbook,
        vec![Edit::Relate {
            piece: PieceId("routes/claude+runner".into()),
            kind: "adapted-injection".into(),
            reason: "app wires concrete Claude and adapts it into runner.".into(),
            cite: vec!["route:r-single".into(), "fact:f-pass-runner".into()],
        }],
    );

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

    let report = inspect_page(&page(&built.map), &["r-single"]);
    assert_eq!(
        report.lines().collect::<Vec<_>>(),
        [
            "app->claude arrows: claude>app:wires",
            "app->runner arrows: app>runner:adapts",
            "runner->worker arrows: worker>runner:unreviewed",
            "r-single: claude>app:wires=[claude>app:wires] app>runner:adapts=[app>runner:adapts]",
        ]
    );
}
