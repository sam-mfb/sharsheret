use super::*;
use crate::fixture::{self, Scratch};
use crate::store::DirStore;
use crate::workbook::{ByteOffsets, ClusterPlan, Presentation, present};

struct Session {
    _scratch: Scratch,
    store: DirStore,
}

impl Session {
    fn new() -> Session {
        Session::of(&fixture::graph())
    }

    fn of(graph: &project_graph::ProjectGraph) -> Session {
        let scratch = Scratch::new();
        let store = DirStore::new(&scratch.0);
        let workbook = present(
            graph,
            &Presentation {
                page_size: 1,
                source: &ByteOffsets,
                command: Some("sst eval"),
                clusters: &ClusterPlan::proposed(),
            },
        );
        store
            .save_workbook(&workbook, &instructions("sst eval", &workbook))
            .unwrap();
        Session {
            _scratch: scratch,
            store,
        }
    }

    fn run(&self, line: &[&str]) -> (Outcome, String) {
        let args: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        let mut out = Vec::new();
        let outcome = run("sst eval", &args, &self.store, &mut out).unwrap();
        (outcome, String::from_utf8(out).unwrap())
    }

    fn fail(&self, line: &[&str]) -> CommandError {
        let args: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        run("sst eval", &args, &self.store, &mut Vec::new()).unwrap_err()
    }
}

const JUDGE_DISK: &[&str] = &[
    "judge",
    "module:disk",
    "--concern",
    "Keeps records in files.",
    "--kind",
    "effect",
    "--cluster",
    "Storage",
    "--reason",
    "It implements the store contract.",
    "--cite",
    "route:r-impl",
    "--cite",
    "fact:f-impl",
];

#[test]
fn a_recorded_judgment_is_stored_and_shown_with_its_piece() {
    let session = Session::new();
    let (outcome, text) = session.run(JUDGE_DISK);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded module:disk.\n");
    let (_, shown) = session.run(&["show", "module/disk"]);
    assert!(
        shown.contains("Module disk")
            && shown.contains("effect in Storage: Keeps records in files.")
    );
    let (_, index) = session.run(&["index"]);
    assert!(
        index
            .lines()
            .any(|l| l.contains("done") && l.contains("module/disk"))
    );
}

#[test]
fn a_refused_answer_explains_why_and_stores_nothing() {
    let session = Session::new();
    let (outcome, text) = session.run(&[
        "judge",
        "disk",
        "--concern",
        "x",
        "--kind",
        "storage",
        "--cluster",
        "S",
        "--reason",
        "r",
        "--cite",
        "route:nope",
    ]);
    assert_eq!(outcome, Outcome::Refused);
    assert!(text.starts_with("Not recorded:"));
    assert!(
        text.contains("\"storage\" is not a module kind")
            && text.contains("route:nope is not in this graph")
    );
    assert!(session.store.load_answers().unwrap().is_empty());
}

#[test]
fn relationships_print_their_identifier_and_can_be_withdrawn() {
    let session = Session::new();
    let (_, text) = session.run(&[
        "relate",
        "routes/app+disk",
        "--kind",
        "full-injection",
        "--reason",
        "app builds it.",
        "--cite",
        "route:r-wire",
    ]);
    assert_eq!(text, "Recorded relationship routes/app+disk#1.\n");
    let (_, shown) = session.run(&["show", "routes/app+disk"]);
    assert!(shown.contains("Relationship routes/app+disk#1: full-injection, citing route:r-wire."));
    let (_, withdrawn) = session.run(&["withdraw", "routes/app+disk#1"]);
    assert_eq!(withdrawn, "Recorded the withdrawal of routes/app+disk#1.\n");
    assert!(
        session.store.load_answers().unwrap()[&PieceId("routes/app+disk".into())]
            .relationships
            .is_empty()
    );
}

#[test]
fn show_gives_a_handle_in_full_and_a_chosen_page_of_a_piece() {
    let session = Session::new();
    let (_, route) = session.run(&["show", "route:r-wire"]);
    assert!(route.starts_with("route:r-wire") && route.contains("via fact:f-construct"));
    let (_, first) = session.run(&["show", "module/app", "--page", "1"]);
    assert!(first.contains("Module app"));
    assert!(matches!(
        session.fail(&["show", "module/app", "--page", "2"]),
        CommandError::Usage(_)
    ));
    assert!(matches!(
        session.fail(&["show", "nowhere"]),
        CommandError::Usage(_)
    ));
}

#[test]
fn submit_refuses_while_problems_remain_and_any_later_answer_clears_the_submission() {
    let session = Session::new();
    session.run(JUDGE_DISK);
    let (outcome, text) = session.run(&["submit"]);
    assert_eq!(outcome, Outcome::Refused);
    assert!(text.contains("no cluster list is recorded") && text.contains("Not submitted."));
    assert!(!session.store.submitted().unwrap());
    session.run(&["clusters", "Storage"]);
    let (outcome, text) = session.run(&["submit"]);
    assert_eq!(outcome, Outcome::Done, "{text}");
    assert!(session.store.submitted().unwrap());
    // Submitting reports the counts the answers hold, from the workbook.
    assert!(
        text.contains(
            "Submitted: 1 of 3 modules judged and 0 deferred, 0 relationships, 0 routes set aside."
        ),
        "{text}"
    );
    session.run(&["defer", "app", "--reason", "Needs a look at main."]);
    assert!(!session.store.submitted().unwrap());
}

#[test]
fn set_aside_routes_count_toward_their_piece() {
    let session = Session::new();
    let (_, text) = session.run(&[
        "skip-route",
        "route:r-write",
        "--reason",
        "A log file write.",
    ]);
    assert_eq!(text, "Recorded route:r-write as set aside.\n");
    let (_, index) = session.run(&["index"]);
    assert!(
        index
            .lines()
            .any(|l| l.contains("done") && l.contains("routes/app "))
    );
}

#[test]
fn malformed_commands_are_usage_errors() {
    let session = Session::new();
    for line in [
        &["dance"][..],
        &["judge", "disk", "--kind", "effect"],
        &["defer", "disk", "--reason"],
        &["defer", "disk", "--reason", "r", "--colour", "red"],
        &["index", "extra"],
        &["defer", "disk", "--reason", "a", "--reason", "b"],
    ] {
        assert!(
            matches!(session.fail(line), CommandError::Usage(_)),
            "{line:?}"
        );
    }
}

#[test]
fn commands_need_a_workbook_except_help() {
    let scratch = Scratch::new();
    let store = DirStore::new(&scratch.0);
    let mut out = Vec::new();
    assert_eq!(
        run("sst eval", &["help".to_string()], &store, &mut out).unwrap(),
        Outcome::Done
    );
    assert!(String::from_utf8(out).unwrap().contains("skip-route"));
    let error = run("sst eval", &["index".to_string()], &store, &mut Vec::new()).unwrap_err();
    assert!(matches!(error, CommandError::NoWorkbook(_)));
}

#[test]
fn the_instructions_name_the_project_and_the_command() {
    let workbook = present(
        &fixture::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let text = instructions("sst eval", &workbook);
    assert!(text.starts_with("# Evaluating fixture"));
    assert!(text.contains("`sst eval submit`"));
}

#[test]
fn the_instructions_define_each_relationship_kind() {
    let workbook = present(
        &fixture::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let text = instructions("sst eval", &workbook);
    assert!(text.contains(checking::RELATIONSHIP_KINDS));
}

#[test]
fn skip_rest_sets_aside_the_uncovered_routes_of_a_piece_and_says_how_many() {
    let session = Session::new();
    let (outcome, text) = session.run(&[
        "skip-rest",
        "routes/app",
        "--reason",
        "Formatting and file writes.",
    ]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded routes/app.\n1 routes set aside.\n");
    let (_, again) = session.run(&["skip-rest", "routes/app", "--reason", "Again."]);
    assert_eq!(again, "Recorded routes/app.\n0 routes set aside.\n");
    let (_, index) = session.run(&["index"]);
    assert!(
        index
            .lines()
            .any(|l| l.contains("done") && l.contains("routes/app "))
    );
}

#[test]
fn show_pages_through_every_site_of_a_route_used_at_many() {
    use project_graph::{FactId, RouteId};
    let mut graph = fixture::graph();
    let write = graph.facts[&FactId("f-write".into())].clone();
    let sites: Vec<FactId> = (1..=100).map(|n| FactId(format!("f-write-{n}"))).collect();
    for (n, id) in sites.iter().enumerate() {
        let mut fact = write.clone();
        fact.site.as_mut().unwrap().bytes = n * 10..n * 10 + 5;
        graph.facts.insert(id.clone(), fact);
    }
    let route = graph.routes.get_mut(&RouteId("r-write".into())).unwrap();
    route.use_sites = sites.clone();
    route.hops[0].facts = sites;
    let session = Session::of(&graph);

    // The routes piece names the first sites and says where the rest are.
    let piece = session.run(&["show", "routes/app"]).1;
    assert!(piece.contains("fact:f-write-3 ("), "{piece}");
    assert!(!piece.contains("fact:f-write-4 ("), "{piece}");
    assert!(
        piece.contains("and 97 more, which `sst eval show route:r-write` lists"),
        "{piece}"
    );

    // The route's handle lists every site, a page at a time.
    let first = session.run(&["show", "route:r-write"]).1;
    assert!(first.contains("explains the uses at 100 sites:"), "{first}");
    assert!(first.contains("\n    fact:f-write-4 ("), "{first}");
    assert!(
        first.contains("(page 1 of 3; `show route:r-write --page N` shows another)"),
        "{first}"
    );
    let all: String = (1..=3)
        .map(|page| {
            session
                .run(&["show", "route:r-write", "--page", &page.to_string()])
                .1
        })
        .collect();
    for n in 1..=100 {
        assert_eq!(
            all.matches(&format!("fact:f-write-{n} (")).count(),
            2,
            "site {n} is listed as a use and as the hop's fact"
        );
    }
    assert!(matches!(
        session.fail(&["show", "route:r-write", "--page", "4"]),
        CommandError::Usage(_)
    ));
}

#[test]
fn reopen_undoes_a_set_aside_route_or_reason_group_and_clears_submission() {
    let mut graph = fixture::graph();
    let extra = graph.routes[&project_graph::RouteId("r-wire".into())].clone();
    graph
        .routes
        .insert(project_graph::RouteId("r-wire-2".into()), extra.clone());
    graph
        .routes
        .insert(project_graph::RouteId("r-wire-3".into()), extra);
    let session = Session::of(&graph);

    session.run(&[
        "skip-route",
        "route:r-wire",
        "--reason",
        "Accidental single skip.",
    ]);
    session.run(&[
        "skip-rest",
        "routes/app+disk",
        "--reason",
        "Accidental batch skip.",
    ]);
    assert_eq!(session.run(&["submit"]).0, Outcome::Done);
    assert!(session.store.submitted().unwrap());

    // Undo one route; submission clears and progress drops from done.
    let (outcome, text) = session.run(&["reopen", "route:r-wire"]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded the reopening of route:r-wire.\n");
    assert!(!session.store.submitted().unwrap());
    let (_, index) = session.run(&["index"]);
    assert!(
        index
            .lines()
            .any(|l| l.contains("2 of 3 routes") && l.contains("routes/app+disk")),
        "{index}"
    );
    let (_, shown) = session.run(&["show", "routes/app+disk"]);
    assert!(!shown.contains("Set aside route:r-wire:"));
    assert!(shown.contains("Set aside route:r-wire-2: Accidental batch skip."));

    // Undo the batch by reason.
    let (outcome, text) = session.run(&[
        "reopen",
        "routes/app+disk",
        "--reason",
        "Accidental batch skip.",
    ]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(
        text,
        "Recorded reopening in routes/app+disk.\n2 routes reopened.\n"
    );
    let (_, index) = session.run(&["index"]);
    assert!(
        index
            .lines()
            .any(|l| l.contains("not started") && l.contains("routes/app+disk")),
        "{index}"
    );

    // Undo all set-aside routes of a piece without naming a reason.
    session.run(&["skip-route", "route:r-write", "--reason", "Skipped."]);
    let (outcome, text) = session.run(&["reopen", "routes/app"]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(
        text,
        "Recorded reopening in routes/app.\n1 route reopened.\n"
    );

    // Bad usage and refused reopens.
    assert!(matches!(
        session.fail(&["reopen", "route:r-write", "--reason", "Skipped."]),
        CommandError::Usage(_)
    ));
    let (outcome, text) = session.run(&["reopen", "route:r-write"]);
    assert_eq!(outcome, Outcome::Refused);
    assert!(text.contains("is not set aside"), "{text}");
}

#[test]
fn check_and_relate_warn_on_other_roles_with_counts_without_refusing() {
    let session = Session::new();
    let (outcome, text) = session.run(&[
        "relate",
        "routes/app+disk",
        "--kind",
        "other:injected-through-program",
        "--reason",
        "app passes DiskStore unchanged.",
        "--cite",
        "route:r-wire",
    ]);
    assert_eq!(outcome, Outcome::Done);
    assert!(
        text.contains("Warning (other:injected-through-program):"),
        "{text}"
    );
    assert!(text.contains("wires followed by full-injection"), "{text}");

    let (outcome, check_out) = session.run(&["check"]);
    assert_eq!(outcome, Outcome::Done);
    assert!(
        check_out.contains("Warning (other:injected-through-program): other:injected-through-program is used in 1 relationship"),
        "{check_out}"
    );
    assert!(check_out.contains("0 problems, 1 warnings;"), "{check_out}");

    // Submit still accepts warnings.
    let (outcome, submit_out) = session.run(&["submit"]);
    assert_eq!(outcome, Outcome::Done, "{submit_out}");
    assert!(submit_out.contains("Submitted:"), "{submit_out}");
}

#[test]
fn help_and_instructions_mention_reopen() {
    let workbook = present(
        &fixture::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let text = instructions("sst eval", &workbook);
    assert!(text.contains("reopen <route>"));
    assert!(text.contains("reopen <routes piece> [--reason <text>]"));
    assert!(text.contains("undo it with `reopen`"));
}

#[test]
fn commands_accept_routes_by_the_id_map_toml_shows() {
    let mut graph = fixture::graph();
    let write = graph.routes[&project_graph::RouteId("r-write".into())].clone();
    graph
        .routes
        .insert(project_graph::RouteId("route:8151".into()), write);
    let session = Session::of(&graph);

    // Rust-style map.toml ID (`route:8151` for workbook handle `route:route:8151`).
    let (outcome, shown) = session.run(&["show", "route:8151"]);
    assert_eq!(outcome, Outcome::Done);
    assert!(shown.starts_with("route:route:8151\n"), "{shown}");

    let (outcome, text) = session.run(&["skip-route", "route:8151", "--reason", "Plumbing."]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded route:route:8151 as set aside.\n");

    let (outcome, text) = session.run(&["reopen", "route:8151"]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded the reopening of route:route:8151.\n");

    assert!(matches!(
        session.fail(&["reopen", "route:8151", "--reason", "Plumbing."]),
        CommandError::Usage(_)
    ));

    let (outcome, text) = session.run(&[
        "relate",
        "routes/app",
        "--kind",
        "incidental",
        "--reason",
        "Writes a file.",
        "--cite",
        "route:8151",
    ]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded relationship routes/app#1.\n");
    let (_, piece) = session.run(&["show", "routes/app"]);
    assert!(
        piece.contains("citing route:route:8151."),
        "stored under the canonical handle: {piece}"
    );

    // TypeScript/fixture-style map.toml ID (`r-write` for workbook handle `route:r-write`).
    let (outcome, shown) = session.run(&["show", "r-write"]);
    assert_eq!(outcome, Outcome::Done);
    assert!(shown.starts_with("route:r-write\n"), "{shown}");
    assert_eq!(
        session
            .run(&["skip-route", "r-write", "--reason", "Skip."])
            .0,
        Outcome::Done
    );
    let (outcome, text) = session.run(&["reopen", "r-write"]);
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(text, "Recorded the reopening of route:r-write.\n");
}

#[test]
fn relate_and_check_warn_when_full_injection_starts_at_the_implementers_construction() {
    use project_graph::{
        BuildUnit, Dispatch, Endpoint, Fact, FactId, FactKind, Hop, Item, ItemId, ItemKind, Module,
        ModuleId, Route, RouteEnd, RouteId, Support, UnitId, Visibility,
    };
    let mut graph = fixture::graph();
    graph.modules.insert(
        ModuleId("server".into()),
        Module {
            name: "server".into(),
            root: "crates/server".into(),
        },
    );
    graph.units.insert(
        UnitId("server/lib".into()),
        BuildUnit {
            module: ModuleId("server".into()),
            target: "lib".into(),
            settings: Default::default(),
        },
    );
    graph.items.insert(
        ItemId("app::FakeStore".into()),
        Item {
            module: ModuleId("app".into()),
            name: "FakeStore".into(),
            kind: ItemKind::Type,
            visibility: Visibility::Exported,
            signature: None,
            declaration: None,
        },
    );
    graph.items.insert(
        ItemId("server::new".into()),
        Item {
            module: ModuleId("server".into()),
            name: "new".into(),
            kind: ItemKind::Function,
            visibility: Visibility::Exported,
            signature: None,
            declaration: None,
        },
    );
    let it = |id: &str| Endpoint::Item(ItemId(id.into()));
    for (id, subject, kind, object) in [
        (
            "f-app-server",
            it("app::main"),
            FactKind::Call(Dispatch::Direct),
            it("server::new"),
        ),
        (
            "f-self-construct",
            it("app::main"),
            FactKind::Construct,
            it("app::FakeStore"),
        ),
        (
            "f-app-pass",
            it("app::main"),
            FactKind::Pass,
            it("server::new"),
        ),
    ] {
        graph.facts.insert(
            FactId(id.into()),
            Fact {
                unit: UnitId("app/lib".into()),
                subject,
                kind,
                object,
                site: None,
            },
        );
    }
    graph.routes.insert(
        RouteId("r-self".into()),
        Route {
            use_sites: vec![],
            origin: it("app::FakeStore"),
            hops: vec![
                Hop {
                    to: it("app::main"),
                    facts: vec![FactId("f-self-construct".into())],
                    support: Support::Established,
                },
                Hop {
                    to: it("server::new"),
                    facts: vec![FactId("f-app-pass".into())],
                    support: Support::Established,
                },
            ],
            end: RouteEnd::ReachedUse,
        },
    );
    let session = Session::of(&graph);
    let (outcome, text) = session.run(&[
        "relate",
        "routes/app+server",
        "--kind",
        "full-injection",
        "--reason",
        "app hands FakeStore to server.",
        "--cite",
        "r-self",
    ]);
    assert_eq!(outcome, Outcome::Done);
    assert!(
        text.contains(
            "Warning (relationship routes/app+server#1): route:r-self starts at app's own construction"
        ),
        "{text}"
    );
    let (outcome, check_out) = session.run(&["check"]);
    assert_eq!(outcome, Outcome::Done);
    assert!(check_out.contains("0 problems, 1 warnings;"), "{check_out}");
    let (outcome, submit_out) = session.run(&["submit"]);
    assert_eq!(outcome, Outcome::Done, "{submit_out}");
    assert!(submit_out.contains("Submitted:"), "{submit_out}");
}
