use super::*;
use crate::testing;
use project_graph::{FactId, RouteEnd};

struct EveryTenBytes;

impl SourceLines for EveryTenBytes {
    fn lines(&self, span: &SourceSpan) -> Option<(usize, usize)> {
        Some((
            span.bytes.start / 10 + 1,
            span.bytes.end.saturating_sub(1) / 10 + 1,
        ))
    }
}

fn workbook(page_size: usize) -> Workbook {
    present(
        &testing::graph(),
        &Presentation {
            page_size,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    )
}

fn ids(workbook: &Workbook) -> Vec<&str> {
    workbook.pieces.iter().map(|p| p.id.0.as_str()).collect()
}

#[test]
fn pieces_are_modules_then_clusters_then_routes_grouped_by_their_end_modules() {
    let workbook = workbook(10);
    assert_eq!(
        ids(&workbook),
        [
            "module/app",
            "module/disk",
            "module/store",
            "clusters",
            "routes/app",
            "routes/app+disk",
            "routes/disk+store"
        ]
    );
    assert_eq!(
        workbook.piece_of_route("route:r-write").unwrap().id.0,
        "routes/app"
    );
    assert_eq!(
        workbook.piece_of_route("route:r-impl").unwrap().id.0,
        "routes/disk+store"
    );
    assert_eq!(workbook.graph, "fixture@1");
}

#[test]
fn every_route_fact_and_item_is_indexed_with_the_modules_it_touches_and_its_fact_kinds() {
    let workbook = workbook(10);
    assert_eq!(workbook.refs.len(), 3 + 3 + 3);
    let wire = &workbook.refs["route:r-wire"];
    assert_eq!(
        wire.modules,
        BTreeSet::from(["app".to_string(), "disk".to_string()])
    );
    assert_eq!(wire.fact_kinds, BTreeSet::from(["construct".to_string()]));
    let implements = &workbook.refs["fact:f-impl"];
    assert_eq!(
        implements.modules,
        BTreeSet::from(["disk".to_string(), "store".to_string()])
    );
    assert!(implements.detail.contains("implements"));
    assert!(!workbook.refs.contains_key("module:app"));
}

#[test]
fn a_module_piece_lists_its_items_gaps_and_routes_and_how_to_answer() {
    let workbook = workbook(10);
    let page = &workbook.piece(&PieceId::module("app")).unwrap().pages[0];
    assert!(page.contains("item:app::main"));
    assert!(page.contains("macro not expanded"));
    assert!(page.contains("route:r-wire"));
    assert!(page.contains("route:r-write"));
    assert!(!page.contains("route:r-impl"));
    assert!(page.contains("sst eval judge module:app"));
}

#[test]
fn long_lists_are_paged_and_each_page_repeats_the_heading_and_instructions() {
    let mut graph = testing::graph();
    let mut second = graph.items[&project_graph::ItemId("app::main".into())].clone();
    second.name = "helper".into();
    graph
        .items
        .insert(project_graph::ItemId("app::helper".into()), second);
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 1,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let pages = &workbook.piece(&PieceId::module("app")).unwrap().pages;
    assert_eq!(pages.len(), 2);
    assert!(pages[0].contains("(page 1 of 2)") && pages[1].contains("(page 2 of 2)"));
    assert!(pages[0].contains("item:app::helper") && pages[1].contains("item:app::main"));
    assert!(pages.iter().all(|p| {
        p.contains("Routes that start, pass through or end in this module: 2")
            && p.contains("sst eval defer")
    }));
}

#[test]
fn a_module_piece_counts_its_routes_by_where_they_lead_and_names_the_piece_that_lists_them() {
    let workbook = workbook(10);
    let app = &workbook.piece(&PieceId::module("app")).unwrap().pages[0];
    assert!(app.contains("- 1 with disk, listed in routes/app+disk; for example route:r-wire"));
    assert!(app.contains("- 1 leaving for std, listed in routes/app; for example route:r-write"));
    let disk = &workbook.piece(&PieceId::module("disk")).unwrap().pages[0];
    assert!(disk.contains("with store, listed in routes/disk+store"));
    assert!(disk.contains("with app, listed in routes/app+disk"));
}

#[test]
fn spans_show_lines_when_the_source_is_available_and_byte_offsets_otherwise() {
    let with_lines = present(
        &testing::graph(),
        &Presentation {
            page_size: 10,
            source: &EveryTenBytes,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    assert!(
        with_lines.refs["fact:f-impl"]
            .detail
            .contains("crates/disk/src/lib.rs:4")
    );
    assert!(
        workbook(10).refs["fact:f-impl"]
            .detail
            .contains("crates/disk/src/lib.rs bytes 30..40")
    );
}

#[test]
fn a_workbook_survives_being_written_out_and_read_back() {
    // The store writes workbooks as JSON; the shape must round-trip.
    let workbook = workbook(10);
    let text = serde_json::to_string(&workbook).unwrap();
    assert_eq!(serde_json::from_str::<Workbook>(&text).unwrap(), workbook);
}

#[test]
fn without_a_command_pieces_hold_the_evidence_and_no_command_lines() {
    let workbook = present(
        &testing::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: None,
            clusters: &ClusterPlan::proposed(),
        },
    );
    for piece in &workbook.pieces {
        for page in &piece.pages {
            assert!(
                !page.contains("sst eval") && !page.contains("To record"),
                "{page}"
            );
        }
    }
    let module = &workbook.piece(&PieceId::module("app")).unwrap().pages[0];
    assert!(module.contains("item:app::main") && module.contains("route:r-wire"));
    let clusters = &workbook.piece(&PieceId::clusters()).unwrap().pages[0];
    assert!(clusters.contains("Every cluster a module judgment names must be listed."));
}

#[test]
fn every_module_piece_shows_the_routes_left_out_of_the_whole_graph() {
    let mut graph = testing::graph();
    route_cleanup::exclude(&mut graph, &["std".to_string()], |name| {
        name.starts_with("std::")
    });
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    for module in ["app", "disk", "store"] {
        let page = &workbook.piece(&PieceId::module(module)).unwrap().pages[0];
        assert!(
            page.contains(
                "Coverage gaps for the whole graph:\n- Routes that start in the excluded packages std are left out: 0 routes and 0 facts removed."
            ),
            "{page}"
        );
    }
    let app = &workbook.piece(&PieceId::module("app")).unwrap().pages[0];
    assert!(
        app.contains("Coverage gaps:\n- macro not expanded"),
        "{app}"
    );
}

#[test]
fn a_route_used_at_many_sites_shows_the_first_few_and_counts_the_rest() {
    let mut graph = testing::graph();
    let write = graph.facts[&FactId("f-write".into())].clone();
    let sites: Vec<FactId> = (1..=5).map(|n| FactId(format!("f-write-{n}"))).collect();
    for (n, id) in sites.iter().enumerate() {
        let mut fact = write.clone();
        fact.site.as_mut().unwrap().bytes = n * 10..n * 10 + 5;
        graph.facts.insert(id.clone(), fact);
    }
    let route = graph.routes.get_mut(&RouteId("r-write".into())).unwrap();
    route.use_sites = sites.clone();
    route.hops[0].facts = sites.clone();
    route.end = RouteEnd::Stopped {
        at: sites,
        reason: "no origin".into(),
    };
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let info = &workbook.refs["route:r-write"];
    // The handle's own detail names every site of every list.
    let detail = &info.detail;
    assert!(
        detail.contains("explains the uses at 5 sites:\n    fact:f-write-1 ("),
        "{detail}"
    );
    for n in 1..=5 {
        assert_eq!(
            detail.matches(&format!("fact:f-write-{n} (")).count(),
            3,
            "site {n} is a use, the hop's fact and a stop: {detail}"
        );
    }
    assert!(detail.contains("stops: no origin; at\n"), "{detail}");
    // Pieces show the summary, which names the first few and points to the
    // handle for the rest.
    let summary = info.summary.as_deref().unwrap();
    assert_eq!(info.brief_detail(), summary);
    assert!(
        summary.contains("explains the uses at 5 sites: fact:f-write-1 ("),
        "{summary}"
    );
    assert_eq!(
        summary
            .matches("and 2 more, which `sst eval show route:r-write` lists")
            .count(),
        3,
        "{summary}"
    );
    assert!(!summary.contains("fact:f-write-4"), "{summary}");
    let piece = &workbook.piece_of_route("route:r-write").unwrap().pages[0];
    assert!(piece.contains(summary), "{piece}");
    // A route with one fact per list needs no summary.
    assert_eq!(workbook.refs["route:r-wire"].summary, None);
    for n in 1..=5 {
        assert!(workbook.refs.contains_key(&format!("fact:f-write-{n}")));
    }
}

#[test]
fn without_a_command_a_summary_counts_the_rest_without_naming_a_command() {
    let mut graph = testing::graph();
    let write = graph.facts[&FactId("f-write".into())].clone();
    let sites: Vec<FactId> = (1..=4).map(|n| FactId(format!("f-write-{n}"))).collect();
    for id in &sites {
        graph.facts.insert(id.clone(), write.clone());
    }
    graph
        .routes
        .get_mut(&RouteId("r-write".into()))
        .unwrap()
        .use_sites = sites;
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: None,
            clusters: &ClusterPlan::proposed(),
        },
    );
    let summary = workbook.refs["route:r-write"].brief_detail();
    assert!(summary.contains(") and 1 more\n"), "{summary}");
    assert!(!summary.contains("show"), "{summary}");
}

fn planned_workbook(clusters: ClusterPlan) -> Workbook {
    present(
        &testing::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &clusters,
        },
    )
}

#[test]
fn the_clusters_piece_asks_for_the_list_from_top_to_bottom() {
    let workbook = workbook(10);
    let page = &workbook.piece(&PieceId::clusters()).unwrap().pages[0];
    assert!(page.contains("from top to bottom"));
    assert!(page.contains("sst eval clusters <name>"));
    assert_eq!(workbook.fixed_clusters, None);
}

#[test]
fn a_fixed_list_is_stated_in_the_clusters_piece_and_every_module_piece() {
    let workbook = planned_workbook(
        ClusterPlan::fixed(vec!["Program".into(), "Storage".into()], BTreeMap::new()).unwrap(),
    );
    assert_eq!(
        workbook.fixed_clusters,
        Some(vec!["Program".to_string(), "Storage".to_string()])
    );
    let clusters = &workbook.piece(&PieceId::clusters()).unwrap().pages[0];
    assert!(clusters.contains("fixed, from top to bottom: \"Program\", \"Storage\""));
    assert!(!clusters.contains("sst eval clusters"));
    let module = &workbook.piece(&PieceId::module("disk")).unwrap().pages[0];
    assert!(
        module.contains("The clusters are fixed, from top to bottom: \"Program\", \"Storage\"")
    );
    assert!(module.contains("If none fits, defer"));
}

#[test]
fn a_module_piece_shows_the_modules_earlier_cluster_as_a_hint() {
    let workbook = planned_workbook(
        ClusterPlan::fixed(
            vec!["Program".into(), "Storage".into()],
            BTreeMap::from([("disk".to_string(), "Storage".to_string())]),
        )
        .unwrap(),
    );
    let disk = &workbook.piece(&PieceId::module("disk")).unwrap().pages[0];
    assert!(disk.contains("An earlier evaluation put this module in cluster \"Storage\""));
    let app = &workbook.piece(&PieceId::module("app")).unwrap().pages[0];
    assert!(!app.contains("earlier evaluation"));
}

#[test]
fn a_workbook_saved_before_clusters_could_be_fixed_still_loads() {
    let mut saved = serde_json::to_value(workbook(10)).unwrap();
    let fields = saved.as_object_mut().unwrap();
    fields.remove("fixed_clusters");
    fields.remove("uses");
    let loaded: Workbook = serde_json::from_value(saved).unwrap();
    assert_eq!(loaded.fixed_clusters, None);
    assert!(loaded.uses.is_empty());
}

#[test]
fn an_empty_blank_or_repeating_list_cannot_be_fixed() {
    let fixed = |names: &[&str]| {
        ClusterPlan::fixed(
            names.iter().map(|n| n.to_string()).collect(),
            BTreeMap::new(),
        )
    };
    assert_eq!(fixed(&[]), Err(InvalidClusterList::Empty));
    assert_eq!(fixed(&["Program", "  "]), Err(InvalidClusterList::Blank));
    assert_eq!(
        fixed(&["Program", "Base", "Program"]),
        Err(InvalidClusterList::Repeated("Program".into()))
    );
    let plan = fixed(&["Program", "Base"]).unwrap();
    let names: Vec<&str> = plan
        .fixed_clusters()
        .unwrap()
        .iter()
        .map(|c| c.0.as_str())
        .collect();
    assert_eq!(names, ["Program", "Base"]);
}

#[test]
fn route_handle_resolves_both_workbook_handles_and_map_route_ids() {
    let mut graph = testing::graph();
    let wire = graph.routes[&RouteId("r-wire".into())].clone();
    graph.routes.insert(RouteId("route:8151".into()), wire);
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    // Rust-style IDs (`route:8151` in map.toml, `route:route:8151` in workbook).
    assert_eq!(
        workbook.route_handle("route:route:8151").as_deref(),
        Some("route:route:8151")
    );
    assert_eq!(
        workbook.route_handle("route:8151").as_deref(),
        Some("route:route:8151")
    );
    // TypeScript/fixture-style IDs (`r-wire` in map.toml, `route:r-wire` in workbook).
    assert_eq!(
        workbook.route_handle("route:r-wire").as_deref(),
        Some("route:r-wire")
    );
    assert_eq!(
        workbook.route_handle("r-wire").as_deref(),
        Some("route:r-wire")
    );
    assert_eq!(workbook.route_handle("route:nope"), None);
    assert_eq!(workbook.route_handle("routes/app"), None);
}

#[test]
fn self_constructed_routes_are_marked_only_when_the_implementer_pushes_directly() {
    use project_graph::{
        BuildUnit, Endpoint, Fact, FactKind, Hop, Item, ItemKind, Module, Route, Support, UnitId,
        Visibility,
    };
    let mut graph = testing::graph();
    for name in ["server", "worker"] {
        graph.modules.insert(
            ModuleId(name.into()),
            Module {
                name: name.into(),
                root: format!("crates/{name}"),
            },
        );
        graph.units.insert(
            UnitId(format!("{name}/lib")),
            BuildUnit {
                module: ModuleId(name.into()),
                target: "lib".into(),
                settings: BTreeMap::new(),
            },
        );
    }
    let add_item = |graph: &mut ProjectGraph, id: &str, module: &str, name: &str, kind| {
        graph.items.insert(
            project_graph::ItemId(id.into()),
            Item {
                module: ModuleId(module.into()),
                name: name.into(),
                kind,
                visibility: Visibility::Exported,
                signature: None,
                declaration: None,
            },
        );
    };
    add_item(
        &mut graph,
        "app::FakeStore",
        "app",
        "FakeStore",
        ItemKind::Type,
    );
    add_item(&mut graph, "disk::new", "disk", "new", ItemKind::Function);
    add_item(
        &mut graph,
        "server::new",
        "server",
        "new",
        ItemKind::Function,
    );
    add_item(
        &mut graph,
        "worker::run",
        "worker",
        "run",
        ItemKind::Function,
    );

    let it = |id: &str| Endpoint::Item(project_graph::ItemId(id.into()));
    let add_fact = |graph: &mut ProjectGraph, id: &str, unit: &str, subject, kind, object| {
        graph.facts.insert(
            FactId(id.into()),
            Fact {
                unit: UnitId(format!("{unit}/lib")),
                subject,
                kind,
                object,
                site: None,
            },
        );
    };
    // app uses server and disk; server uses worker.
    add_fact(
        &mut graph,
        "f-app-uses-server",
        "app",
        it("app::main"),
        FactKind::Call(project_graph::Dispatch::Direct),
        it("server::new"),
    );
    add_fact(
        &mut graph,
        "f-app-uses-disk",
        "app",
        it("app::main"),
        FactKind::Call(project_graph::Dispatch::Direct),
        it("disk::new"),
    );
    add_fact(
        &mut graph,
        "f-server-uses-worker",
        "server",
        it("server::new"),
        FactKind::Call(project_graph::Dispatch::Direct),
        it("worker::run"),
    );
    // Value moves.
    add_fact(
        &mut graph,
        "f-self-construct",
        "app",
        it("app::main"),
        FactKind::Construct,
        it("app::FakeStore"),
    );
    add_fact(
        &mut graph,
        "f-app-pass-server",
        "app",
        it("app::main"),
        FactKind::Pass,
        it("server::new"),
    );
    add_fact(
        &mut graph,
        "f-server-pass-worker",
        "server",
        it("server::new"),
        FactKind::Pass,
        it("worker::run"),
    );
    add_fact(
        &mut graph,
        "f-disk-construct",
        "disk",
        it("disk::new"),
        FactKind::Construct,
        it("disk::DiskStore"),
    );
    add_fact(
        &mut graph,
        "f-disk-return-app",
        "app",
        it("disk::new"),
        FactKind::Return,
        it("app::main"),
    );

    let mk_route = |origin, hops: Vec<(Endpoint, &str)>| Route {
        use_sites: vec![],
        origin,
        hops: hops
            .into_iter()
            .map(|(to, fact)| Hop {
                to,
                facts: vec![FactId(fact.into())],
                support: Support::Established,
            })
            .collect(),
        end: RouteEnd::ReachedUse,
    };
    // 1. Self-constructed 2-module route: app::FakeStore -> app::main -> server::new.
    graph.routes.insert(
        RouteId("r-self-2".into()),
        mk_route(
            it("app::FakeStore"),
            vec![
                (it("app::main"), "f-self-construct"),
                (it("server::new"), "f-app-pass-server"),
            ],
        ),
    );
    // 2. Self-constructed 3-module route: app::FakeStore -> app::main -> server::new -> worker::run.
    graph.routes.insert(
        RouteId("r-self-3".into()),
        mk_route(
            it("app::FakeStore"),
            vec![
                (it("app::main"), "f-self-construct"),
                (it("server::new"), "f-app-pass-server"),
                (it("worker::run"), "f-server-pass-worker"),
            ],
        ),
    );
    // 3. Receiver-pulled factory route (Docker pattern): disk::DiskStore -> disk::new -> app::main (return) -> server::new.
    graph.routes.insert(
        RouteId("r-pulled".into()),
        mk_route(
            it("disk::DiskStore"),
            vec![
                (it("disk::new"), "f-disk-construct"),
                (it("app::main"), "f-disk-return-app"),
                (it("server::new"), "f-app-pass-server"),
            ],
        ),
    );

    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    assert_eq!(
        workbook.refs["route:r-self-2"].self_constructed,
        Some(SelfConstructed {
            origin: "app".into(),
            receiver: "server".into(),
            first_step_facts: vec!["fact:f-app-pass-server".into()],
            passes_on: false,
        })
    );
    assert_eq!(
        workbook.refs["route:r-self-3"].self_constructed,
        Some(SelfConstructed {
            origin: "app".into(),
            receiver: "server".into(),
            first_step_facts: vec!["fact:f-app-pass-server".into()],
            passes_on: true,
        })
    );
    assert_eq!(workbook.refs["route:r-pulled"].self_constructed, None);
    assert_eq!(workbook.refs["route:r-wire"].self_constructed, None);
}
