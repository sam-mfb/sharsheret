//! End-to-end test for a value a module calls a method on, as in kkt-web
//! calling kkt-entropy's provided `random_chars` on the `Entropy` it holds.
//! `entropy-os`'s `OsEntropy` is wired into `app`, handed to `web`'s
//! `Sessions::new`, and `web` calls `entropy`'s `Entropy::random_chars` on
//! it: the value moves into the method's `self`. The route is judged full
//! injection, but only the hand-off into `web` passes it on; the call into
//! `entropy` is use. Runs through `graph-evaluation-assembly`,
//! `map-builder::build_map`, `map-web`'s page data and the viewer's
//! `traces.js` under Node.

use graph_evaluator_manual::answers::{Answers, Edit, record};
use graph_evaluator_manual::checking::assemble;
use graph_evaluator_manual::workbook::{ByteOffsets, ClusterPlan, PieceId, Presentation, present};
use map_builder::build_map;
use map_web::page;
use project_graph::*;
use project_map::{DependencyId, Review, UseRole};
use std::collections::BTreeMap;
use std::process::Command;

fn graph() -> ProjectGraph {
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
    let item = |id: &str, module: &str, kind: ItemKind| {
        (
            ItemId(id.into()),
            Item {
                module: ModuleId(module.into()),
                name: id.rsplit("::").next().unwrap().into(),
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
    let place = |owner: &str, projection: &str| Endpoint::Place {
        owner: ItemId(owner.into()),
        projection: projection.into(),
    };
    ProjectGraph {
        id: GraphId("method-call@1".into()),
        build: Build {
            project: "method-call".into(),
            source_revision: "abc".into(),
            target: "app".into(),
            configuration: "default".into(),
        },
        modules: BTreeMap::from([
            module("app"),
            module("web"),
            module("entropy"),
            module("entropy-os"),
        ]),
        units: BTreeMap::from([
            unit("app"),
            unit("web"),
            unit("entropy"),
            unit("entropy-os"),
        ]),
        items: BTreeMap::from([
            item("app::main", "app", ItemKind::Function),
            item("web::Sessions::new", "web", ItemKind::Method),
            item("entropy::Entropy", "entropy", ItemKind::Type),
            item(
                "entropy::Entropy::random_chars",
                "entropy",
                ItemKind::Method,
            ),
            item("entropy_os::OsEntropy", "entropy-os", ItemKind::Type),
            item("web::FixedEntropy", "web", ItemKind::Type),
        ]),
        facts: BTreeMap::from([
            fact(
                "f-impl",
                "entropy-os",
                it("entropy_os::OsEntropy"),
                FactKind::Implements,
                it("entropy::Entropy"),
            ),
            fact(
                "f-app-names-os",
                "app",
                it("app::main"),
                FactKind::TypeReference,
                it("entropy_os::OsEntropy"),
            ),
            fact(
                "f-app-calls-web",
                "app",
                it("app::main"),
                FactKind::Call(Dispatch::Direct),
                it("web::Sessions::new"),
            ),
            fact(
                "f-web-calls-entropy",
                "web",
                it("web::Sessions::new"),
                FactKind::Call(Dispatch::Direct),
                it("entropy::Entropy::random_chars"),
            ),
            fact(
                "f-coerce",
                "app",
                it("entropy_os::OsEntropy"),
                FactKind::Coerce,
                place("app::main", "_1"),
            ),
            fact(
                "f-pass-web",
                "app",
                place("app::main", "_1"),
                FactKind::Pass,
                place("web::Sessions::new", "argument 1"),
            ),
            fact(
                "f-web-builds",
                "web",
                it("web::FixedEntropy"),
                FactKind::Construct,
                place("web::Sessions::new", "_4"),
            ),
            fact(
                "f-web-calls-on",
                "web",
                place("web::Sessions::new", "_4"),
                FactKind::Pass,
                place("entropy::Entropy::random_chars", "self"),
            ),
            fact(
                "f-call-on",
                "web",
                place("web::Sessions::new", "argument 1"),
                FactKind::Pass,
                place("entropy::Entropy::random_chars", "self"),
            ),
        ]),
        routes: BTreeMap::from([
            // web builds its own FixedEntropy and calls random_chars on it:
            // a route along web -> entropy alone, whose one step is a call.
            (
                RouteId("r-local".into()),
                Route {
                    use_sites: vec![FactId("f-web-calls-entropy".into())],
                    origin: it("web::FixedEntropy"),
                    hops: [
                        (place("web::Sessions::new", "_4"), "f-web-builds"),
                        (
                            place("entropy::Entropy::random_chars", "self"),
                            "f-web-calls-on",
                        ),
                    ]
                    .into_iter()
                    .map(|(to, f)| Hop {
                        to,
                        facts: vec![FactId(f.into())],
                        support: Support::Established,
                    })
                    .collect(),
                    end: RouteEnd::ReachedUse,
                },
            ),
            (
                RouteId("r".into()),
                Route {
                    use_sites: vec![FactId("f-web-calls-entropy".into())],
                    origin: it("entropy_os::OsEntropy"),
                    hops: [
                        (place("app::main", "_1"), "f-coerce"),
                        (place("web::Sessions::new", "argument 1"), "f-pass-web"),
                        (place("entropy::Entropy::random_chars", "self"), "f-call-on"),
                    ]
                    .into_iter()
                    .map(|(to, f)| Hop {
                        to,
                        facts: vec![FactId(f.into())],
                        support: Support::Established,
                    })
                    .collect(),
                    end: RouteEnd::ReachedUse,
                },
            ),
        ]),
        gaps: vec![],
    }
}

fn role_of(map: &project_map::ProjectMap, from: &str, to: &str) -> Vec<UseRole> {
    let id = DependencyId {
        from: project_map::ModuleId(from.into()),
        to: project_map::ModuleId(to.into()),
    };
    match &map.dependencies[&id].description {
        Review::Judged { judgment, .. } => std::iter::once(judgment.role.clone())
            .chain(judgment.other_roles.iter().cloned())
            .collect(),
        _ => vec![],
    }
}

#[test]
fn a_method_called_on_the_value_is_use_not_a_hand_off_on_the_map_and_the_page() {
    let graph = graph();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let piece = workbook
        .pieces
        .iter()
        .find(|piece| {
            piece.id.0.starts_with("routes/") && piece.id.0.contains("entropy+entropy-os")
        })
        .map(|piece| piece.id.clone())
        .unwrap_or_else(|| PieceId("routes/entropy+entropy-os".into()));
    let recorded = record(
        &workbook,
        &Answers::new(),
        Edit::Relate {
            piece,
            kind: "full-injection".into(),
            reason: "app wires OsEntropy in and hands it to web.".into(),
            cite: vec!["route:r".into()],
        },
    )
    .expect("the relationship is valid");
    assert!(
        recorded.warnings.is_empty(),
        "unexpected warnings: {:?}",
        recorded.warnings
    );
    let assembled = assemble(&workbook, &recorded.answers).expect("valid evaluation");
    assert!(
        assembled.warnings.is_empty(),
        "unexpected warnings: {:?}",
        assembled.warnings
    );
    let built = build_map(&graph, &assembled.evaluation).expect("graph matches");
    assert!(built.problems.is_empty(), "{:?}", built.problems);

    // The map: app wires OsEntropy in and hands it to web in full; web's
    // call on it into entropy takes no moving role.
    assert_eq!(role_of(&built.map, "app", "entropy-os"), [UseRole::Wires]);
    assert_eq!(role_of(&built.map, "app", "web"), [UseRole::FullInjection]);
    assert_eq!(role_of(&built.map, "web", "entropy"), Vec::<UseRole>::new());

    // The page traces the same steps, each on its real arrow.
    let html = page(&built.map);
    let start = html.find(r#"id="map-data">"#).unwrap() + r#"id="map-data">"#.len();
    let data = &html[start..start + html[start..].find("</script>").unwrap()];
    let traces = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../map-web/src/viewer/traces.js"
    );
    let script = format!(
        r#"
const Traces = require({traces:?});
const view = {data};
const arrows = view.edges.flatMap((e) => e.arrows.map((a) => ({{ ...e, roles: a.roles, tail: a.tail, head: a.head }})));
const route = view.routes.find((r) => r.id === "r");
console.log(Traces.stepsOf(route).map((step) => {{
  const found = arrows.filter((a) => Traces.isArrowOf(step, a)).length;
  return `${{step.from}}>${{step.to}}:${{step.role}}=${{found}}`;
}}).join(" "));
console.log(route.hops.map((hop) => hop.receiver).join(" "));
"#
    );
    let output = Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("node runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let out = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "entropy-os>app:wires=1 app>web:injects=1",
            "false false true"
        ]
    );
}

/// The map from these answers, recorded in the piece `piece` of the graph's
/// workbook.
fn built(edits: Vec<(&str, &str, Vec<&str>)>) -> project_map::ProjectMap {
    let graph = graph();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let mut answers = Answers::new();
    for (piece, kind, cite) in edits {
        answers = record(
            &workbook,
            &answers,
            Edit::Relate {
                piece: PieceId(piece.into()),
                kind: kind.into(),
                reason: "A reason.".into(),
                cite: cite.into_iter().map(String::from).collect(),
            },
        )
        .expect("the relationship is valid")
        .answers;
    }
    let assembled = assemble(&workbook, &answers).expect("valid evaluation");
    let built = build_map(&graph, &assembled.evaluation).expect("graph matches");
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    built.map
}

#[test]
fn a_route_along_one_dependency_whose_only_step_is_a_call_on_the_value_moves_nothing() {
    use graph_evaluator_manual::checking::Rule;

    let graph = graph();
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    // Judged wires or full-injection on the receiver-only route alone:
    // the check warns, and the map still gives web -> entropy no moving role.
    for kind in ["wires", "full-injection"] {
        let recorded = record(
            &workbook,
            &Answers::new(),
            Edit::Relate {
                piece: PieceId("routes/entropy+web".into()),
                kind: kind.into(),
                reason: "A reason.".into(),
                cite: vec!["route:r-local".into()],
            },
        )
        .expect("the relationship is valid");
        assert_eq!(
            recorded.warnings.iter().map(|w| w.rule).collect::<Vec<_>>(),
            [Rule::MovingRoleOnMethodReceiver],
            "kind {kind}: {:?}",
            recorded.warnings
        );
    }
    let map = built(vec![(
        "routes/entropy+web",
        "full-injection",
        vec!["route:r-local"],
    )]);
    assert_eq!(role_of(&map, "web", "entropy"), Vec::<UseRole>::new());
    // A direct use judged on the same route has no warning and still applies.
    let recorded = record(
        &workbook,
        &Answers::new(),
        Edit::Relate {
            piece: PieceId("routes/entropy+web".into()),
            kind: "direct-use".into(),
            reason: "web calls entropy::Entropy::random_chars on FixedEntropy.".into(),
            cite: vec!["route:r-local".into()],
        },
    )
    .expect("the relationship is valid");
    assert!(
        recorded.warnings.is_empty(),
        "unexpected warnings: {:?}",
        recorded.warnings
    );
    let map = built(vec![(
        "routes/entropy+web",
        "direct-use",
        vec!["route:r-local"],
    )]);
    assert_eq!(role_of(&map, "web", "entropy"), [UseRole::DirectUse]);
}
