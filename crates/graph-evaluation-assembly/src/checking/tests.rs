use super::*;
use crate::answers::PieceAnswers;
use crate::testing;
use crate::workbook::{ByteOffsets, ClusterPlan, Presentation, present};
use std::collections::BTreeMap;

fn workbook() -> Workbook {
    present(
        &testing::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    )
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn judged(kind: &str, cluster: &str, cite: &[&str]) -> ModuleAnswer {
    ModuleAnswer::Judged {
        concern: "A concern.".into(),
        kind: kind.into(),
        cluster: cluster.into(),
        reason: "A reason.".into(),
        cite: strings(cite),
    }
}

fn relationship(kind: &str, cite: &[&str]) -> RelationshipAnswer {
    RelationshipAnswer {
        kind: kind.into(),
        reason: "A reason.".into(),
        cite: strings(cite),
    }
}

fn piece<'a>(answers: &'a mut Answers, id: &str) -> &'a mut PieceAnswers {
    answers.entry(PieceId(id.into())).or_default()
}

fn rules(findings: &[Finding]) -> Vec<Rule> {
    findings.iter().map(|f| f.rule).collect()
}

/// Answers covering every module, the clusters and every route.
fn complete() -> Answers {
    let mut answers = Answers::new();
    piece(&mut answers, "module/app").modules.insert(
        "app".into(),
        judged("composition", "Program", &["route:r-wire"]),
    );
    piece(&mut answers, "module/disk").modules.insert(
        "disk".into(),
        judged("effect", "Storage", &["route:r-impl"]),
    );
    piece(&mut answers, "module/store").modules.insert(
        "store".into(),
        ModuleAnswer::Deferred {
            reason: "Unclear.".into(),
        },
    );
    piece(&mut answers, "clusters").clusters = Some(strings(&["Program", "Storage"]));
    piece(&mut answers, "routes/disk+store")
        .relationships
        .insert(
            "routes/disk+store#1".into(),
            relationship("implements", &["route:r-impl", "fact:f-impl"]),
        );
    piece(&mut answers, "routes/app+disk").relationships.insert(
        "routes/app+disk#1".into(),
        relationship("full-injection", &["route:r-wire"]),
    );
    piece(&mut answers, "routes/app")
        .set_aside
        .insert("route:r-write".into(), "Incidental file write.".into());
    answers
}

#[test]
fn complete_answers_assemble_into_the_evaluation_with_graph_references() {
    let assembled = assemble(&workbook(), &complete()).unwrap();
    assert!(assembled.warnings.is_empty());
    let evaluation = assembled.evaluation;
    assert_eq!(evaluation.graph, GraphId("fixture@1".into()));
    assert_eq!(
        evaluation
            .clusters
            .iter()
            .map(|c| c.0.as_str())
            .collect::<Vec<_>>(),
        ["Program", "Storage"]
    );
    assert_eq!(
        evaluation.modules[&ModuleId("disk".into())],
        Decision::Judged {
            judgment: ModuleJudgment {
                concern: "A concern.".into(),
                kind: ModuleKind::Effect,
                cluster: ClusterName("Storage".into()),
            },
            reason: "A reason.".into(),
            evidence: vec![GraphRef::from(project_graph::RouteId("r-impl".into()))],
        }
    );
    assert_eq!(
        evaluation.modules[&ModuleId("store".into())],
        Decision::Deferred {
            reason: "Unclear.".into()
        }
    );
    assert_eq!(
        evaluation.set_aside,
        BTreeMap::from([(
            project_graph::RouteId("r-write".into()),
            "Incidental file write.".into()
        )])
    );
    assert_eq!(evaluation.relationships.len(), 2);
    let graph = testing::graph();
    let cited = evaluation.relationships.iter().flat_map(|r| &r.evidence);
    assert!(cited.into_iter().all(|r| graph.resolve(r).is_some()));
}

#[test]
fn any_problem_stops_the_evaluation_and_every_problem_is_reported() {
    let mut answers = complete();
    piece(&mut answers, "module/app")
        .modules
        .insert("app".into(), judged("glue", "Program", &[]));
    piece(&mut answers, "routes/app").relationships.insert(
        "routes/app#1".into(),
        relationship("other:", &["route:r-write", "fact:"]),
    );
    let problems = assemble(&workbook(), &answers).unwrap_err();
    assert_eq!(
        rules(&problems),
        [
            Rule::UnknownModuleKind,
            Rule::NoCitations,
            Rule::UnknownRelationshipKind,
            Rule::MalformedHandle
        ]
    );
}

#[test]
fn empty_texts_are_problems() {
    let mut answers = complete();
    piece(&mut answers, "module/app").modules.insert(
        "app".into(),
        ModuleAnswer::Judged {
            concern: " ".into(),
            kind: "logic".into(),
            cluster: "Program".into(),
            reason: String::new(),
            cite: strings(&["route:r-wire"]),
        },
    );
    piece(&mut answers, "module/store").modules.insert(
        "store".into(),
        ModuleAnswer::Deferred {
            reason: String::new(),
        },
    );
    piece(&mut answers, "routes/app")
        .set_aside
        .insert("route:r-write".into(), String::new());
    let review = review(&workbook(), &answers);
    assert_eq!(rules(&review.problems), [Rule::EmptyText; 4]);
}

#[test]
fn answers_in_the_wrong_place_are_problems() {
    let mut answers = complete();
    piece(&mut answers, "module/app").modules.insert(
        "disk".into(),
        judged("effect", "Storage", &["route:r-impl"]),
    );
    piece(&mut answers, "module/app").clusters = Some(strings(&["Program"]));
    piece(&mut answers, "routes/app")
        .set_aside
        .insert("route:r-impl".into(), "Wrong piece.".into());
    piece(&mut answers, "elsewhere")
        .modules
        .insert("app".into(), judged("logic", "Program", &["route:r-wire"]));
    let review = review(&workbook(), &answers);
    assert_eq!(
        rules(&review.problems),
        [
            Rule::UnknownSubject,
            Rule::WrongPiece,
            Rule::WrongPiece,
            Rule::WrongPiece
        ]
    );
}

#[test]
fn the_cluster_list_must_exist_once_a_module_is_judged_and_must_not_repeat() {
    let mut answers = complete();
    answers.remove(&PieceId::clusters());
    assert_eq!(
        rules(&review(&workbook(), &answers).problems),
        [Rule::MissingClusterList]
    );
    piece(&mut answers, "clusters").clusters =
        Some(strings(&["Program", "Storage", "Program", ""]));
    assert_eq!(
        rules(&review(&workbook(), &answers).problems),
        [Rule::DuplicateCluster, Rule::EmptyText]
    );
}

#[test]
fn deferring_every_module_needs_no_cluster_list() {
    let mut answers = Answers::new();
    piece(&mut answers, "module/app").modules.insert(
        "app".into(),
        ModuleAnswer::Deferred {
            reason: "Later.".into(),
        },
    );
    let assembled = assemble(&workbook(), &answers).unwrap();
    assert!(assembled.evaluation.clusters.is_empty());
}

#[test]
fn relationships_without_routes_or_with_unshown_kinds_are_kept_with_warnings() {
    let mut answers = complete();
    piece(&mut answers, "routes/disk+store")
        .relationships
        .insert(
            "routes/disk+store#2".into(),
            relationship("implements", &["item:disk::DiskStore"]),
        );
    let assembled = assemble(&workbook(), &answers).unwrap();
    assert_eq!(
        rules(&assembled.warnings),
        [Rule::NoRouteCited, Rule::KindNotShown]
    );
    assert_eq!(assembled.evaluation.relationships.len(), 3);
}

#[test]
fn progress_counts_routes_cited_anywhere_or_set_aside() {
    let workbook = workbook();
    let mut answers = Answers::new();
    piece(&mut answers, "routes/disk+store")
        .relationships
        .insert(
            "routes/disk+store#1".into(),
            relationship("implements", &["route:r-impl", "route:r-wire"]),
        );
    let progress: BTreeMap<String, Progress> = progress(&workbook, &answers)
        .into_iter()
        .map(|(id, p)| (id.0, p))
        .collect();
    assert_eq!(progress["module/app"], Progress::NotStarted);
    assert_eq!(progress["clusters"], Progress::NotStarted);
    assert_eq!(progress["routes/disk+store"], Progress::Done);
    assert_eq!(progress["routes/app+disk"], Progress::Done);
    assert_eq!(progress["routes/app"], Progress::NotStarted);
    let complete: Vec<Progress> = super::progress(&workbook, &complete())
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    assert!(complete.iter().all(|p| *p == Progress::Done));
}

#[test]
fn kinds_read_from_their_written_names() {
    assert_eq!(module_kind("contract"), Some(ModuleKind::Contract));
    assert_eq!(module_kind("Contract"), None);
    assert_eq!(
        relationship_kind("adapted-injection"),
        Some(RelationshipKind::AdaptedInjection)
    );
    assert_eq!(
        relationship_kind("other:logging"),
        Some(RelationshipKind::Other("logging".into()))
    );
    assert_eq!(relationship_kind("other: "), None);
}

fn fixed_workbook(clusters: &[&str]) -> Workbook {
    present(
        &testing::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::fixed(strings(clusters), BTreeMap::new()).unwrap(),
        },
    )
}

/// `complete`, with `store` judged in a cluster instead of deferred.
fn store_judged(cluster: &str) -> Answers {
    let mut answers = complete();
    piece(&mut answers, "module/store").modules.insert(
        "store".into(),
        judged("contract", cluster, &["item:store::Store"]),
    );
    answers
}

#[test]
fn a_module_that_uses_a_module_in_a_higher_cluster_is_warned_about() {
    // disk implements store's contract, so disk uses store.
    let mut answers = store_judged("Contracts");
    piece(&mut answers, "clusters").clusters = Some(strings(&["Program", "Contracts", "Storage"]));
    let assembled = assemble(&workbook(), &answers).unwrap();
    assert_eq!(rules(&assembled.warnings), [Rule::UpwardDependency]);
    let warning = &assembled.warnings[0];
    assert_eq!(warning.subject, Subject::Module("disk".into()));
    assert!(warning.message.contains("module:store"));
    assert!(warning.message.contains("fact:f-impl"));
}

#[test]
fn a_module_that_uses_its_own_or_a_lower_cluster_is_not_warned_about() {
    for list in [
        &["Program", "Storage", "Contracts"][..],
        &["Program", "Storage"][..],
    ] {
        let cluster = list.last().unwrap();
        let mut answers = store_judged(cluster);
        piece(&mut answers, "clusters").clusters = Some(strings(list));
        let assembled = assemble(&workbook(), &answers).unwrap();
        assert!(assembled.warnings.is_empty(), "{list:?}");
    }
}

#[test]
fn the_workbook_records_which_module_uses_which_from_use_facts_only() {
    let workbook = workbook();
    // f-impl makes disk use store. f-construct, where app builds a
    // DiskStore, is not a use fact, and f-write leaves the project.
    assert_eq!(
        workbook.uses,
        BTreeMap::from([(
            "disk".to_string(),
            BTreeMap::from([("store".to_string(), "fact:f-impl".to_string())])
        )])
    );
}

#[test]
fn impl_of_local_trait_for_foreign_type_records_the_impls_module_as_the_user() {
    let mut graph = testing::graph();
    graph.items.insert(
        project_graph::ItemId("app::LocalTrait".into()),
        project_graph::Item {
            module: ModuleId("app".into()),
            name: "LocalTrait".into(),
            kind: project_graph::ItemKind::Type,
            visibility: project_graph::Visibility::Exported,
            signature: None,
            declaration: None,
        },
    );
    // `app` implements its own `LocalTrait` for `disk::DiskStore`.
    graph.facts.insert(
        project_graph::FactId("f-local-trait".into()),
        project_graph::Fact {
            unit: project_graph::UnitId("app/lib".into()),
            subject: project_graph::Endpoint::Item(project_graph::ItemId("disk::DiskStore".into())),
            kind: project_graph::FactKind::Implements,
            object: project_graph::Endpoint::Item(project_graph::ItemId("app::LocalTrait".into())),
            site: None,
        },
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
    // `app` uses `disk`, NOT `disk` using `app`.
    assert_eq!(
        workbook.uses.get("app"),
        Some(&BTreeMap::from([(
            "disk".to_string(),
            "fact:f-local-trait".to_string()
        )]))
    );
    assert!(!workbook.uses["disk"].contains_key("app"));

    // Placing `app` in `Program` above `disk` in `Storage` triggers no upward warning.
    let mut answers = store_judged("Contracts");
    piece(&mut answers, "clusters").clusters = Some(strings(&["Program", "Storage", "Contracts"]));
    let assembled = assemble(&workbook, &answers).unwrap();
    assert!(assembled.warnings.is_empty(), "{:?}", assembled.warnings);
}

#[test]
fn a_fixed_list_is_the_cluster_list_and_needs_no_answer() {
    let workbook = fixed_workbook(&["Program", "Storage", "Unused"]);
    let mut answers = complete();
    answers.remove(&PieceId::clusters());
    let assembled = assemble(&workbook, &answers).unwrap();
    assert!(assembled.warnings.is_empty());
    assert_eq!(
        assembled
            .evaluation
            .clusters
            .iter()
            .map(|c| c.0.as_str())
            .collect::<Vec<_>>(),
        ["Program", "Storage", "Unused"]
    );
    let clusters = progress(&workbook, &answers)
        .into_iter()
        .find(|(id, _)| *id == PieceId::clusters());
    assert_eq!(clusters, Some((PieceId::clusters(), Progress::Done)));
}

#[test]
fn with_a_fixed_list_a_judgment_naming_another_cluster_is_a_problem() {
    let workbook = fixed_workbook(&["Program", "Files"]);
    let mut answers = complete();
    answers.remove(&PieceId::clusters());
    assert_eq!(
        rules(&review(&workbook, &answers).problems),
        [Rule::UnlistedCluster]
    );
}

#[test]
fn with_a_fixed_list_a_recorded_list_is_ignored_with_a_warning() {
    let workbook = fixed_workbook(&["Program", "Storage"]);
    let mut answers = complete();
    piece(&mut answers, "clusters").clusters = Some(strings(&["Storage", "Program", "Other"]));
    let assembled = assemble(&workbook, &answers).unwrap();
    assert_eq!(rules(&assembled.warnings), [Rule::RecordedListIgnored]);
    assert_eq!(
        assembled
            .evaluation
            .clusters
            .iter()
            .map(|c| c.0.as_str())
            .collect::<Vec<_>>(),
        ["Program", "Storage"]
    );
}

#[test]
fn other_roles_warn_with_distinct_names_counts_and_suggestions_without_refusing() {
    let mut answers = complete();
    piece(&mut answers, "routes/app+disk").relationships.insert(
        "routes/app+disk#2".into(),
        relationship("other:injected-through-program", &["route:r-wire"]),
    );
    piece(&mut answers, "routes/disk+store")
        .relationships
        .insert(
            "routes/disk+store#2".into(),
            relationship(
                "other:injected-through-program",
                &["route:r-impl", "route:r-wire"],
            ),
        );
    piece(&mut answers, "routes/app").relationships.insert(
        "routes/app#1".into(),
        relationship("other:custom-bridge", &["route:r-write"]),
    );
    // Add two more relationships with the first other-role name to verify
    // the "and N more" summary when more than 3 relationships share a name.
    piece(&mut answers, "routes/app").relationships.insert(
        "routes/app#2".into(),
        relationship("other:injected-through-program", &["route:r-write"]),
    );
    piece(&mut answers, "routes/app").relationships.insert(
        "routes/app#3".into(),
        relationship("other:injected-through-program", &["route:r-write"]),
    );

    let assembled = assemble(&workbook(), &answers).unwrap();
    assert_eq!(
        rules(&assembled.warnings),
        [Rule::OtherRelationshipKind, Rule::OtherRelationshipKind]
    );
    assert_eq!(
        assembled.warnings[0].subject,
        Subject::OtherRole("injected-through-program".into())
    );
    assert!(
        assembled.warnings[0]
            .message
            .contains("other:injected-through-program is used in 4 relationships"),
        "{}",
        assembled.warnings[0].message
    );
    assert!(
        assembled.warnings[0].message.contains("and 1 more"),
        "{}",
        assembled.warnings[0].message
    );
    assert!(
        assembled.warnings[0].message.contains("citing 3 routes"),
        "{}",
        assembled.warnings[0].message
    );
    assert!(
        assembled.warnings[0]
            .message
            .contains("wires followed by full-injection"),
        "{}",
        assembled.warnings[0].message
    );

    assert_eq!(
        assembled.warnings[1].subject,
        Subject::OtherRole("custom-bridge".into())
    );
    assert!(
        assembled.warnings[1].message.contains(
            "other:custom-bridge is used in 1 relationship (routes/app#1), citing 1 route"
        ),
        "{}",
        assembled.warnings[1].message
    );
    assert!(
        assembled.warnings[1]
            .message
            .contains("prefer a defined role (direct-use"),
        "{}",
        assembled.warnings[1].message
    );

    // Other(String) stays legal in the assembled evaluation.
    assert!(
        assembled
            .evaluation
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Other("injected-through-program".into()))
    );
    assert!(
        assembled
            .evaluation
            .relationships
            .iter()
            .any(|r| r.kind == RelationshipKind::Other("custom-bridge".into()))
    );
}

#[test]
fn other_role_suggestions_match_known_patterns_and_leave_unknown_ones_open() {
    for name in [
        "injected-through-program",
        "implementation-received-through-program",
        "runtime-implementation",
        "injected-by-program",
        "pass-through",
    ] {
        let suggestion = suggest_defined_role(name).expect(name);
        assert!(
            suggestion.contains("wires") && suggestion.contains("full-injection"),
            "{name}: {suggestion}"
        );
    }
    assert!(
        suggest_defined_role("wraps-client")
            .unwrap()
            .contains("adapted-injection")
    );
    assert!(
        suggest_defined_role("constructs-store")
            .unwrap()
            .contains("wires")
    );
    assert!(
        suggest_defined_role("trait-implements")
            .unwrap()
            .contains("implements")
    );
    assert!(
        suggest_defined_role("supplies-config")
            .unwrap()
            .contains("supplies-input")
    );
    assert!(
        suggest_defined_role("logging")
            .unwrap()
            .contains("incidental")
    );
    assert!(
        suggest_defined_role("direct-call")
            .unwrap()
            .contains("direct-use")
    );
    assert_eq!(suggest_defined_role("persists"), None);
}

#[test]
fn relationship_kinds_explains_multi_hop_wiring_and_full_injection_with_an_example() {
    assert!(RELATIONSHIP_KINDS.starts_with("   - direct-use:"));
    assert!(RELATIONSHIP_KINDS.contains("wires followed by full-injection"));
    assert!(RELATIONSHIP_KINDS.contains("Example:"));
    assert!(RELATIONSHIP_KINDS.contains("routes/disk+worker"));
    assert!(RELATIONSHIP_KINDS.contains("constructs its own implementation"));
    assert!(RELATIONSHIP_KINDS.contains("direct-use as well for the builder's use of the trait"));
    assert!(RELATIONSHIP_KINDS.contains("FakeStore"));
}

#[test]
fn relationship_kinds_says_to_mark_the_adapting_hop_with_an_example() {
    assert!(RELATIONSHIP_KINDS.contains("mark the hop where the adaptation happens"));
    assert!(RELATIONSHIP_KINDS.contains("the fact of the hop from `mcp` into `identity`"));
    assert!(RELATIONSHIP_KINDS.contains("`mcp -> identity` is `adapted-injection`"));
}

#[test]
fn relationship_kinds_explains_user_vs_matchmaker_and_program_side_wire_then_adapt() {
    assert!(RELATIONSHIP_KINDS.contains("concrete types without a trait too"));
    assert!(RELATIONSHIP_KINDS.contains("matchmaker"));
    assert!(RELATIONSHIP_KINDS.contains("record both relationships"));
    assert!(RELATIONSHIP_KINDS.contains("ClaudeCommand"));
    assert!(RELATIONSHIP_KINDS.contains("`claude -> app` is `wires`"));
    assert!(RELATIONSHIP_KINDS.contains("`app -> runner` is `adapted-injection`"));
    assert!(RELATIONSHIP_KINDS.contains("the fact of the hop from `app` into `runner`"));
}

#[test]
fn relationship_kinds_explains_method_calls_on_value_with_examples() {
    assert!(RELATIONSHIP_KINDS.contains("Calling a method on a value"));
    assert!(RELATIONSHIP_KINDS.contains("provided methods or an extension trait's methods"));
    assert!(RELATIONSHIP_KINDS.contains("ends at its last real hand-off"));
    assert!(RELATIONSHIP_KINDS.contains("BackendExt::read"));
    assert!(RELATIONSHIP_KINDS.contains("BackendConnection::connection"));
    assert!(RELATIONSHIP_KINDS.contains("Evolve::migrate"));
}

fn self_constructed_workbook() -> Workbook {
    use project_graph::{
        BuildUnit, Dispatch, Endpoint, Fact, FactId, FactKind, Hop, Item, ItemId, ItemKind, Module,
        Route, RouteEnd, RouteId, Support, UnitId, Visibility,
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
    for (id, module, name, kind) in [
        ("app::FakeStore", "app", "FakeStore", ItemKind::Type),
        ("disk::new", "disk", "new", ItemKind::Function),
        ("server::new", "server", "new", ItemKind::Function),
        ("worker::run", "worker", "run", ItemKind::Function),
    ] {
        graph.items.insert(
            ItemId(id.into()),
            Item {
                module: ModuleId(module.into()),
                name: name.into(),
                kind,
                visibility: Visibility::Exported,
                signature: None,
                declaration: None,
            },
        );
    }
    let it = |id: &str| Endpoint::Item(ItemId(id.into()));
    for (id, unit, subject, kind, object) in [
        (
            "f-app-server",
            "app",
            it("app::main"),
            FactKind::Call(Dispatch::Direct),
            it("server::new"),
        ),
        (
            "f-app-disk",
            "app",
            it("app::main"),
            FactKind::Call(Dispatch::Direct),
            it("disk::new"),
        ),
        (
            "f-server-worker",
            "server",
            it("server::new"),
            FactKind::Call(Dispatch::Direct),
            it("worker::run"),
        ),
        (
            "f-self-construct",
            "app",
            it("app::main"),
            FactKind::Construct,
            it("app::FakeStore"),
        ),
        (
            "f-app-pass",
            "app",
            it("app::main"),
            FactKind::Pass,
            it("server::new"),
        ),
        (
            "f-server-pass",
            "server",
            it("server::new"),
            FactKind::Pass,
            it("worker::run"),
        ),
        (
            "f-disk-construct",
            "disk",
            it("disk::new"),
            FactKind::Construct,
            it("disk::DiskStore"),
        ),
        (
            "f-disk-return",
            "app",
            it("disk::new"),
            FactKind::Return,
            it("app::main"),
        ),
    ] {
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
    }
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
    graph.routes.insert(
        RouteId("r-self-2".into()),
        mk_route(
            it("app::FakeStore"),
            vec![
                (it("app::main"), "f-self-construct"),
                (it("server::new"), "f-app-pass"),
            ],
        ),
    );
    graph.routes.insert(
        RouteId("r-self-3".into()),
        mk_route(
            it("app::FakeStore"),
            vec![
                (it("app::main"), "f-self-construct"),
                (it("server::new"), "f-app-pass"),
                (it("worker::run"), "f-server-pass"),
            ],
        ),
    );
    graph.routes.insert(
        RouteId("r-pulled".into()),
        mk_route(
            it("disk::DiskStore"),
            vec![
                (it("disk::new"), "f-disk-construct"),
                (it("app::main"), "f-disk-return"),
                (it("server::new"), "f-app-pass"),
            ],
        ),
    );
    present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    )
}

#[test]
fn full_injection_on_a_self_constructed_route_warns_without_refusing() {
    let workbook = self_constructed_workbook();

    // Two-module self-constructed route: full-injection warns, wires does not.
    let mut answers = Answers::new();
    piece(&mut answers, "routes/app+server")
        .relationships
        .insert(
            "routes/app+server#1".into(),
            relationship("full-injection", &["route:r-self-2"]),
        );
    let assembled = assemble(&workbook, &answers).unwrap();
    assert_eq!(
        rules(&assembled.warnings),
        [Rule::FullInjectionFromImplementer]
    );
    assert!(
        assembled.warnings[0]
            .message
            .contains("starts at app's own construction and hands it directly to server"),
        "{}",
        assembled.warnings[0].message
    );

    let mut wired = Answers::new();
    piece(&mut wired, "routes/app+server").relationships.insert(
        "routes/app+server#1".into(),
        relationship("wires", &["route:r-self-2"]),
    );
    assert!(assemble(&workbook, &wired).unwrap().warnings.is_empty());

    // Three-module self-constructed route: full-injection alone warns, naming the
    // first step's fact; citing that fact in a wires relationship clears the warning.
    let mut three = Answers::new();
    piece(&mut three, "routes/app+worker").relationships.insert(
        "routes/app+worker#1".into(),
        relationship("full-injection", &["route:r-self-3"]),
    );
    let review_three = review(&workbook, &three);
    assert!(review_three.problems.is_empty());
    assert_eq!(
        rules(&review_three.warnings),
        [Rule::FullInjectionFromImplementer]
    );
    assert!(
        review_three.warnings[0].message.contains("fact:f-app-pass"),
        "{}",
        review_three.warnings[0].message
    );

    piece(&mut three, "routes/app+server").relationships.insert(
        "routes/app+server#1".into(),
        relationship("wires", &["route:r-self-2", "fact:f-app-pass"]),
    );
    assert!(assemble(&workbook, &three).unwrap().warnings.is_empty());

    // Receiver-pulled factory route (Docker pattern): no warning on full-injection.
    let mut pulled = Answers::new();
    piece(&mut pulled, "routes/disk+server")
        .relationships
        .insert(
            "routes/disk+server#1".into(),
            relationship("full-injection", &["route:r-pulled"]),
        );
    assert!(assemble(&workbook, &pulled).unwrap().warnings.is_empty());
}

#[test]
fn adapted_injection_warns_until_a_hop_is_marked_as_the_adapting_one() {
    // disk's store reaches app, which adapts it on the way into server.
    let workbook = self_constructed_workbook();
    let mut answers = Answers::new();
    piece(&mut answers, "routes/disk+server")
        .relationships
        .insert(
            "routes/disk+server#1".into(),
            relationship("adapted-injection", &["route:r-pulled"]),
        );
    // A warning, not a problem: the evaluation still assembles.
    let assembled = assemble(&workbook, &answers).unwrap();
    assert_eq!(rules(&assembled.warnings), [Rule::AdaptingHopMissing]);
    let message = &assembled.warnings[0].message;
    assert!(
        message.contains("route:r-pulled") && message.contains("fact:f-app-pass"),
        "{message}"
    );

    // Citing the hop into server in an adapted-injection relationship marks it.
    piece(&mut answers, "routes/disk+server")
        .relationships
        .get_mut("routes/disk+server#1")
        .unwrap()
        .cite
        .push("fact:f-app-pass".into());
    assert!(assemble(&workbook, &answers).unwrap().warnings.is_empty());

    // Marking a hop with another kind does not mark the adapting one.
    let mut other = Answers::new();
    let relationships = &mut piece(&mut other, "routes/disk+server").relationships;
    relationships.insert(
        "routes/disk+server#1".into(),
        relationship("adapted-injection", &["route:r-pulled"]),
    );
    relationships.insert(
        "routes/disk+server#2".into(),
        relationship("full-injection", &["route:r-pulled", "fact:f-app-pass"]),
    );
    assert!(rules(&review(&workbook, &other).warnings).contains(&Rule::AdaptingHopMissing));
}

#[test]
fn an_adapting_mark_on_a_hop_an_earlier_relationship_already_takes_still_warns() {
    // The map gives a hop the first relationship citing one of its facts.
    // Here an earlier full injection takes the hop into server, so the later
    // adapted injection citing the same fact marks nothing.
    let workbook = self_constructed_workbook();
    let mut answers = Answers::new();
    let relationships = &mut piece(&mut answers, "routes/disk+server").relationships;
    relationships.insert(
        "routes/disk+server#1".into(),
        relationship("full-injection", &["fact:f-app-pass"]),
    );
    relationships.insert(
        "routes/disk+server#2".into(),
        relationship("adapted-injection", &["route:r-pulled", "fact:f-app-pass"]),
    );
    let assembled = assemble(&workbook, &answers).unwrap();
    assert!(
        rules(&assembled.warnings).contains(&Rule::AdaptingHopMissing),
        "{:?}",
        assembled.warnings
    );
    // In the other order, the adapted injection takes the hop.
    let mut answers = Answers::new();
    let relationships = &mut piece(&mut answers, "routes/disk+server").relationships;
    relationships.insert(
        "routes/disk+server#1".into(),
        relationship("adapted-injection", &["route:r-pulled", "fact:f-app-pass"]),
    );
    relationships.insert(
        "routes/disk+server#2".into(),
        relationship("full-injection", &["fact:f-app-pass"]),
    );
    let assembled = assemble(&workbook, &answers).unwrap();
    assert!(
        !rules(&assembled.warnings).contains(&Rule::AdaptingHopMissing),
        "{:?}",
        assembled.warnings
    );
}

fn receiver_steps_workbook() -> Workbook {
    use project_graph::{
        BuildUnit, Dispatch, Endpoint, Fact, FactId, FactKind, Hop, Item, ItemId, ItemKind, Module,
        Route, RouteEnd, RouteId, Support, UnitId, Visibility,
    };
    let mut graph = testing::graph();
    for name in ["db", "db-sqlite", "rules", "helper"] {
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
    for (id, module, name, kind) in [
        ("db::BackendExt::read", "db", "read", ItemKind::Method),
        (
            "db::BackendConnection::connection",
            "db",
            "connection",
            ItemKind::Method,
        ),
        ("db::Evolve::migrate", "db", "migrate", ItemKind::Method),
        (
            "db_sqlite::SqliteStore",
            "db-sqlite",
            "SqliteStore",
            ItemKind::Type,
        ),
        ("db_sqlite::open", "db-sqlite", "open", ItemKind::Function),
        ("rules::Engine::new", "rules", "new", ItemKind::Method),
        (
            "helper::review_self",
            "helper",
            "reviewSelf",
            ItemKind::Function,
        ),
        ("helper::accept", "helper", "accept", ItemKind::Function),
    ] {
        graph.items.insert(
            ItemId(id.into()),
            Item {
                module: ModuleId(module.into()),
                name: name.into(),
                kind,
                visibility: Visibility::Exported,
                signature: None,
                declaration: None,
            },
        );
    }
    let it = |id: &str| Endpoint::Item(ItemId(id.into()));
    let place = |owner: &str, projection: &str| Endpoint::Place {
        owner: ItemId(owner.into()),
        projection: projection.into(),
    };
    for (id, unit, subject, kind, object) in [
        (
            "f-app-uses-sqlite",
            "app",
            it("app::main"),
            FactKind::Call(Dispatch::Direct),
            it("db_sqlite::open"),
        ),
        (
            "f-app-uses-rules",
            "app",
            it("app::main"),
            FactKind::Call(Dispatch::Direct),
            it("rules::Engine::new"),
        ),
        (
            "f-app-uses-helper",
            "app",
            it("app::main"),
            FactKind::Call(Dispatch::Direct),
            it("helper::review_self"),
        ),
        (
            "f-rules-uses-db",
            "rules",
            it("rules::Engine::new"),
            FactKind::Call(Dispatch::Direct),
            it("db::BackendExt::read"),
        ),
        (
            "f-sqlite-uses-db",
            "db-sqlite",
            it("db_sqlite::open"),
            FactKind::Call(Dispatch::Direct),
            it("db::BackendConnection::connection"),
        ),
        (
            "f-sqlite-build",
            "db-sqlite",
            it("db_sqlite::SqliteStore"),
            FactKind::Construct,
            place("db_sqlite::open", "_1"),
        ),
        (
            "f-sqlite-call-conn",
            "db-sqlite",
            place("db_sqlite::open", "_1"),
            FactKind::Pass,
            place("db::BackendConnection::connection", "self"),
        ),
        (
            "f-sqlite-call-migrate",
            "db-sqlite",
            place("db_sqlite::open", "_1"),
            FactKind::Pass,
            place("db::Evolve::migrate", "self"),
        ),
        (
            "f-sqlite-return",
            "app",
            place("db_sqlite::open", "_1"),
            FactKind::Return,
            place("app::main", "_1"),
        ),
        (
            "f-app-pass-rules",
            "app",
            place("app::main", "_1"),
            FactKind::Pass,
            place("rules::Engine::new", "argument 1"),
        ),
        (
            "f-rules-call-read",
            "rules",
            place("rules::Engine::new", "argument 1"),
            FactKind::Pass,
            place("db::BackendExt::read", "self"),
        ),
        (
            "f-app-pass-self-named",
            "app",
            place("app::main", "_1"),
            FactKind::Pass,
            place("helper::review_self", "self (named)"),
        ),
        (
            "f-app-pass-arg0",
            "app",
            place("app::main", "_1"),
            FactKind::Pass,
            place("helper::accept", "argument 0"),
        ),
        (
            "f-sqlite-push-rules",
            "db-sqlite",
            place("db_sqlite::open", "_1"),
            FactKind::Pass,
            place("rules::Engine::new", "argument 1"),
        ),
    ] {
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
    }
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
    // db-sqlite calls db's provided method on its own value: receiver-only.
    graph.routes.insert(
        RouteId("r-provided".into()),
        mk_route(
            it("db_sqlite::SqliteStore"),
            vec![
                (place("db_sqlite::open", "_1"), "f-sqlite-build"),
                (
                    place("db::BackendConnection::connection", "self"),
                    "f-sqlite-call-conn",
                ),
            ],
        ),
    );
    // db-sqlite -> app -> rules -> db::BackendExt::read.self: real hand-offs
    // followed by a trailing method call on the value.
    graph.routes.insert(
        RouteId("r-ext-end".into()),
        mk_route(
            it("db_sqlite::SqliteStore"),
            vec![
                (place("db_sqlite::open", "_1"), "f-sqlite-build"),
                (place("app::main", "_1"), "f-sqlite-return"),
                (
                    place("rules::Engine::new", "argument 1"),
                    "f-app-pass-rules",
                ),
                (place("db::BackendExt::read", "self"), "f-rules-call-read"),
            ],
        ),
    );
    // TypeScript parameter written `self` in source is projected `self (named)`:
    // a real hand-off, not a method receiver.
    graph.routes.insert(
        RouteId("r-self-named".into()),
        mk_route(
            it("db_sqlite::SqliteStore"),
            vec![
                (place("app::main", "_1"), "f-sqlite-return"),
                (
                    place("helper::review_self", "self (named)"),
                    "f-app-pass-self-named",
                ),
            ],
        ),
    );
    // Associated/free function `argument 0`: a real hand-off, not `self`.
    graph.routes.insert(
        RouteId("r-arg0".into()),
        mk_route(
            it("db_sqlite::SqliteStore"),
            vec![
                (place("app::main", "_1"), "f-sqlite-return"),
                (place("helper::accept", "argument 0"), "f-app-pass-arg0"),
            ],
        ),
    );
    // Self-constructed value pushed to rules (one real hand-off), then rules
    // calls db's extension method on it: passes_on stays false.
    graph.routes.insert(
        RouteId("r-self-push-then-call".into()),
        mk_route(
            it("db_sqlite::SqliteStore"),
            vec![
                (place("db_sqlite::open", "_1"), "f-sqlite-build"),
                (
                    place("rules::Engine::new", "argument 1"),
                    "f-sqlite-push-rules",
                ),
                (place("db::BackendExt::read", "self"), "f-rules-call-read"),
            ],
        ),
    );
    present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: None,
            clusters: &ClusterPlan::proposed(),
        },
    )
}

#[test]
fn moving_roles_on_receiver_only_routes_and_facts_warn_without_refusing() {
    let workbook = receiver_steps_workbook();

    // Every moving role warns on a route that crosses modules only via `self`,
    // without bogus FullInjectionFromImplementer or AdaptingHopMissing warnings.
    for kind in [
        "wires",
        "full-injection",
        "adapted-injection",
        "supplies-input",
    ] {
        let mut answers = Answers::new();
        piece(&mut answers, "routes/db+db-sqlite")
            .relationships
            .insert(
                "routes/db+db-sqlite#1".into(),
                relationship(kind, &["route:r-provided"]),
            );
        let assembled = assemble(&workbook, &answers).expect("warning does not refuse");
        assert_eq!(
            rules(&assembled.warnings),
            [Rule::MovingRoleOnMethodReceiver],
            "kind {kind}: {:?}",
            assembled.warnings
        );
        assert!(assembled.warnings[0].message.contains("db-sqlite -> db"));
        assert!(assembled.warnings[0].message.contains("self"));
    }

    // `direct-use` on the same receiver-only route is clean.
    let mut answers = Answers::new();
    piece(&mut answers, "routes/db+db-sqlite")
        .relationships
        .insert(
            "routes/db+db-sqlite#1".into(),
            relationship("direct-use", &["route:r-provided"]),
        );
    assert!(assemble(&workbook, &answers).unwrap().warnings.is_empty());

    // A multi-hop route ending on `self` has real hand-offs before it, so
    // judging it `full-injection` is clean.
    let mut answers = Answers::new();
    piece(&mut answers, "routes/db+db-sqlite")
        .relationships
        .insert(
            "routes/db+db-sqlite#1".into(),
            relationship("full-injection", &["route:r-ext-end"]),
        );
    assert!(assemble(&workbook, &answers).unwrap().warnings.is_empty());

    // Citing the trailing `.self` fact itself in a moving role warns (and for
    // adapted-injection does not satisfy the adapting-hop mark either).
    let mut answers = Answers::new();
    piece(&mut answers, "routes/db+db-sqlite")
        .relationships
        .insert(
            "routes/db+db-sqlite#1".into(),
            relationship(
                "adapted-injection",
                &["route:r-ext-end", "fact:f-rules-call-read"],
            ),
        );
    let assembled = assemble(&workbook, &answers).unwrap();
    assert_eq!(
        rules(&assembled.warnings),
        [Rule::MovingRoleOnMethodReceiver, Rule::AdaptingHopMissing],
        "{:?}",
        assembled.warnings
    );

    // Marking a real hand-off hop of the same route as adapting is clean.
    let mut answers = Answers::new();
    piece(&mut answers, "routes/db+db-sqlite")
        .relationships
        .insert(
            "routes/db+db-sqlite#1".into(),
            relationship(
                "adapted-injection",
                &["route:r-ext-end", "fact:f-app-pass-rules"],
            ),
        );
    assert!(assemble(&workbook, &answers).unwrap().warnings.is_empty());

    // TypeScript `self (named)` and Rust `argument 0` are real hand-offs, not
    // method receivers.
    for route in ["route:r-self-named", "route:r-arg0"] {
        let mut answers = Answers::new();
        piece(&mut answers, "routes/db-sqlite+helper")
            .relationships
            .insert(
                "routes/db-sqlite+helper#1".into(),
                relationship("full-injection", &[route]),
            );
        assert!(
            assemble(&workbook, &answers).unwrap().warnings.is_empty(),
            "{route}"
        );
    }

    // A self-constructed route with one real hand-off followed by a `.self`
    // call has passes_on = false: full-injection warns that the first handoff
    // is wires, and wires is clean.
    let mut answers = Answers::new();
    piece(&mut answers, "routes/db+db-sqlite")
        .relationships
        .insert(
            "routes/db+db-sqlite#1".into(),
            relationship("full-injection", &["route:r-self-push-then-call"]),
        );
    let assembled = assemble(&workbook, &answers).unwrap();
    assert_eq!(
        rules(&assembled.warnings),
        [Rule::FullInjectionFromImplementer],
        "{:?}",
        assembled.warnings
    );
    assert!(
        assembled.warnings[0]
            .message
            .contains("hands it directly to rules")
    );

    let mut answers = Answers::new();
    piece(&mut answers, "routes/db+db-sqlite")
        .relationships
        .insert(
            "routes/db+db-sqlite#1".into(),
            relationship("wires", &["route:r-self-push-then-call"]),
        );
    assert!(assemble(&workbook, &answers).unwrap().warnings.is_empty());
}

#[test]
fn local_paths_and_expanded_path_lists_are_refused_with_guidance() {
    let workbook = workbook();
    let local_paths = vec!["/srv/workbooks/run1".to_string(), "/root".to_string()];

    // Expanded colon-separated path lists and machine-specific paths are refused.
    for (bad, expected_hint) in [
        (
            "Reads /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin to locate tools.",
            "expanded environment variable",
        ),
        (
            "Uses PATH=/usr/local/bin:/usr/bin:/bin to spawn node.",
            "expanded environment variable",
        ),
        (
            "Checks /opt/homebrew/bin:/usr/local/bin on macOS.",
            "expanded environment variable",
        ),
        ("Reads config from /home/devuser/project.", "/home/"),
        ("Reads config from /Users/alice/code.", "/Users/"),
        ("Writes scratch to /tmp/scratch/foo.", "/tmp/"),
        ("Writes scratch to /private/tmp/wb.", "/private/tmp/"),
        ("Runs inside /workspace/repo/src.", "/workspace/"),
        (r"Reads C:\Users\alice\work.", r"C:\Users\"),
        (
            "Notes in /srv/workbooks/run1/pieces.",
            "/srv/workbooks/run1",
        ),
        ("Reads /root/.config/app.", "/root"),
    ] {
        let mut answers = Answers::new();
        piece(&mut answers, "routes/app+disk").relationships.insert(
            "routes/app+disk#1".into(),
            RelationshipAnswer {
                kind: "direct-use".into(),
                reason: bad.into(),
                cite: vec!["route:r-wire".into()],
            },
        );
        let rev = review_with_local_paths(&workbook, &answers, &local_paths);
        assert_eq!(rules(&rev.problems), [Rule::LocalPathInText], "text: {bad}");
        let msg = &rev.problems[0].message;
        assert!(msg.contains(expected_hint), "text: {bad}, msg: {msg}");
        assert!(
            msg.contains("--reason-file -") && msg.contains("<<'EOF'"),
            "missing resubmit guidance for {bad}: {msg}"
        );
    }

    // Check every free-text field: judged concern & reason, deferred reason,
    // set-aside reason, other:<name>, and cluster names.
    let mut all_fields = Answers::new();
    piece(&mut all_fields, "clusters").clusters = Some(vec!["/home/user/layer".into()]);
    piece(&mut all_fields, "module/disk").modules.insert(
        "disk".into(),
        ModuleAnswer::Judged {
            concern: "Stores data under /Users/sam/data.".into(),
            kind: "effect".into(),
            cluster: "/home/user/layer".into(),
            reason: "See /workspace/proj for details.".into(),
            cite: vec!["route:r-impl".into()],
        },
    );
    piece(&mut all_fields, "module/store").modules.insert(
        "store".into(),
        ModuleAnswer::Deferred {
            reason: "Checked /tmp/wb/module.".into(),
        },
    );
    piece(&mut all_fields, "routes/app")
        .set_aside
        .insert("route:r-write".into(), "Local /root/file.".into());
    piece(&mut all_fields, "routes/app+disk")
        .relationships
        .insert(
            "routes/app+disk#1".into(),
            RelationshipAnswer {
                kind: "other:/tmp/role".into(),
                reason: "Clean reason.".into(),
                cite: vec!["route:r-wire".into()],
            },
        );

    let rev = review_with_local_paths(&workbook, &all_fields, &local_paths);
    let local_problems: Vec<&Finding> = rev
        .problems
        .iter()
        .filter(|f| f.rule == Rule::LocalPathInText)
        .collect();
    assert_eq!(local_problems.len(), 7, "{local_problems:#?}");
    assert!(
        local_problems
            .iter()
            .any(|f| f.message.contains("--concern-file -")),
        "{local_problems:#?}"
    );
    assert!(assemble_with_local_paths(&workbook, &all_fields, &local_paths).is_err());
}

#[test]
fn legitimate_paths_identifiers_and_unexpanded_var_names_are_allowed() {
    let workbook = workbook();
    let local_paths = vec!["/srv/workbooks/run1".to_string(), "/root".to_string()];

    for ok_text in [
        "Reads $PATH and $HOME to locate the helper binary.",
        "Calls std::fs::read and std::env::var.",
        "Defined in crates/workspace/src/lib.rs and src/tmp/mod.rs.",
        "Fetches https://example.com/home/page and http://tmp/status.",
        "Cites route:value:call@packages/installer/src/index.ts:227:0.",
        "Reads /etc/ssl/certs for root certificates.",
        "Uses /root-dir/file and /srv/workbooks/run10/notes.",
        "Stores temporary files in /tmp when no cache dir is given.",
    ] {
        let mut answers = Answers::new();
        piece(&mut answers, "routes/app+disk").relationships.insert(
            "routes/app+disk#1".into(),
            RelationshipAnswer {
                kind: "direct-use".into(),
                reason: ok_text.into(),
                cite: vec!["route:r-wire".into()],
            },
        );
        let rev = review_with_local_paths(&workbook, &answers, &local_paths);
        assert!(
            rev.problems.is_empty(),
            "unexpected problem for {ok_text:?}: {:?}",
            rev.problems
        );
    }
}
