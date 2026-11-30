//! End-to-end check across the Rust grapher and `map-builder` on a two-crate
//! fixture carrying both cross-crate impl shapes:
//! - `impl supplier::Backups for consumer::LocalBackups` (foreign trait, local type)
//! - `impl consumer::Describe for supplier::OsBackups` (local trait, foreign type)
//!
//! Both are written in `consumer`, so every dependency arrow and route must
//! point from `consumer` using `supplier`, never `supplier` using `consumer`.

use graph_evaluator::{Clusters, GraphEvaluation, Relationship, RelationshipKind};
use project_graph::{BuildSelection, Endpoint, FactKind, GraphRef, ItemId, ProjectGrapher};
use project_graph_rust::{
    PINNED_TOOLCHAIN, RustGrapher, RustGrapherSettings, ToolchainCargo, build_driver,
};
use project_map::{CitationId, DependencyId, ModuleId, Review, UseRole};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../project-graph-rust/tests/fixture")
}

fn work() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("impl_direction")
}

#[test]
fn both_cross_crate_impl_shapes_produce_arrows_and_routes_pointing_the_right_way() {
    let dir = work();
    let driver = build_driver(PINNED_TOOLCHAIN, &dir.join("driver")).expect("rustc driver builds");
    let grapher = RustGrapher::new(
        ToolchainCargo {
            toolchain: PINNED_TOOLCHAIN.into(),
            driver,
            work_dir: dir.join("build"),
        },
        RustGrapherSettings {
            excluded: vec!["std".into(), "core".into(), "alloc".into()],
        },
    );
    let graph = grapher
        .build_graph(&BuildSelection {
            root: fixture(),
            target: "app/bin:app".into(),
            configuration: "default features".into(),
        })
        .expect("fixture graphs");

    let item = |id: &str| Endpoint::Item(ItemId(id.into()));
    let (ordinary_fact_id, _) = graph
        .facts
        .iter()
        .find(|(_, f)| {
            f.kind == FactKind::Implements
                && f.subject == item("consumer/lib:consumer::LocalBackups")
                && f.object == item("supplier/lib:supplier::Backups")
        })
        .expect("impl ForeignTrait for LocalType fact");
    let (local_trait_fact_id, _) = graph
        .facts
        .iter()
        .find(|(_, f)| {
            f.kind == FactKind::Implements
                && f.subject == item("supplier/lib:supplier::OsBackups")
                && f.object == item("consumer/lib:consumer::Describe")
        })
        .expect("impl LocalTrait for ForeignType fact");

    let (ordinary_route_id, _) = graph
        .routes
        .iter()
        .find(|(_, r)| r.use_sites.contains(ordinary_fact_id))
        .expect("route for ordinary impl");
    let (local_trait_route_id, _) = graph
        .routes
        .iter()
        .find(|(_, r)| r.use_sites.contains(local_trait_fact_id))
        .expect("route for local-trait impl");

    let evaluation = GraphEvaluation {
        graph: graph.id.clone(),
        clusters: Clusters::new(vec![]).unwrap(),
        modules: BTreeMap::new(),
        relationships: vec![Relationship {
            kind: RelationshipKind::Implements,
            reason: "consumer::LocalBackups implements supplier::Backups.".into(),
            evidence: vec![GraphRef::from(ordinary_route_id.clone())],
        }],
        set_aside: BTreeMap::new(),
    };
    let build = map_builder::build_map(&graph, &evaluation).expect("map builds");
    assert_eq!(build.problems, vec![]);
    let map = build.map;
    assert_eq!(map.problems(), vec![]);

    let dep = |from: &str, to: &str| DependencyId {
        from: ModuleId(from.into()),
        to: ModuleId(to.into()),
    };
    // `consumer` uses `supplier`; `supplier` NEVER uses `consumer`.
    assert!(
        !map.dependencies.contains_key(&dep("supplier", "consumer")),
        "supplier must not depend on consumer: {:?}",
        map.dependencies.keys().collect::<Vec<_>>()
    );
    let consumer_uses_supplier = &map.dependencies[&dep("consumer", "supplier")];
    let ordinary_cite = CitationId(format!("fact:{}", ordinary_fact_id.0));
    let local_trait_cite = CitationId(format!("fact:{}", local_trait_fact_id.0));
    assert!(consumer_uses_supplier.evidence.contains(&ordinary_cite));
    assert!(consumer_uses_supplier.evidence.contains(&local_trait_cite));

    // The `implements` relationship reviews `consumer -> supplier`.
    let Review::Judged { judgment, .. } = &consumer_uses_supplier.description else {
        panic!("consumer -> supplier is judged by the implements relationship");
    };
    assert_eq!(judgment.role, UseRole::Implements);

    // Both one-hop routes travel along `consumer -> supplier`.
    for route_id in [ordinary_route_id, local_trait_route_id] {
        let route = &map.routes[&project_map::RouteId(route_id.0.clone())];
        assert_eq!(
            route.hop_dependency(0),
            Some(dep("consumer", "supplier")),
            "route {route_id:?} must travel along consumer -> supplier"
        );
    }

    // Both evidence entries name the true implementer.
    let ordinary_summary = &map.evidence[&ordinary_cite].summary;
    assert!(
        ordinary_summary.contains("LocalBackups")
            && ordinary_summary.contains("implements")
            && ordinary_summary.contains("Backups"),
        "{ordinary_summary}"
    );
    let local_trait_summary = &map.evidence[&local_trait_cite].summary;
    assert!(
        local_trait_summary.contains("OsBackups")
            && local_trait_summary.contains("implements")
            && local_trait_summary.contains("Describe"),
        "{local_trait_summary}"
    );

    // Surface `used_by`: `consumer` uses `supplier::Backups` and `supplier::OsBackups`;
    // `supplier` does not use `consumer::Describe` or `consumer::LocalBackups`.
    let used_by = |module: &str, name: &str| {
        map.modules[&ModuleId(module.into())]
            .surface
            .iter()
            .find(|item| item.name == name)
            .unwrap_or_else(|| panic!("surface item {module}::{name}"))
            .used_by
            .clone()
    };
    assert!(used_by("supplier", "Backups").contains(&ModuleId("consumer".into())));
    assert!(used_by("supplier", "OsBackups").contains(&ModuleId("consumer".into())));
    assert!(!used_by("consumer", "Describe").contains(&ModuleId("supplier".into())));
    assert!(!used_by("consumer", "LocalBackups").contains(&ModuleId("supplier".into())));
}
