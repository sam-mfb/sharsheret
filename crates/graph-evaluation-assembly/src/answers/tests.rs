use super::*;
use crate::testing;
use crate::workbook::{ByteOffsets, ClusterPlan, Presentation, present};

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

fn judge(module: &str, cluster: &str, cite: &[&str]) -> Edit {
    Edit::Judge {
        module: module.into(),
        concern: "Stores records.".into(),
        kind: "effect".into(),
        cluster: cluster.into(),
        reason: "It writes files.".into(),
        cite: cite.iter().map(|c| c.to_string()).collect(),
    }
}

fn relate(piece: &str, cite: &[&str]) -> Edit {
    Edit::Relate {
        piece: PieceId(piece.into()),
        kind: "full-injection".into(),
        reason: "app builds the store and hands it on.".into(),
        cite: cite.iter().map(|c| c.to_string()).collect(),
    }
}

#[test]
fn a_judgment_goes_to_its_module_piece_and_recording_again_replaces_it() {
    let workbook = workbook();
    let first = record(
        &workbook,
        &Answers::new(),
        judge("disk", "Storage", &["item:disk::DiskStore"]),
    )
    .unwrap();
    assert_eq!(first.piece, PieceId::module("disk"));
    assert!(first.warnings.is_empty());
    let second = record(
        &workbook,
        &first.answers,
        judge("module:disk", "Files", &["route:r-impl"]),
    )
    .unwrap();
    let modules = &second.answers[&PieceId::module("disk")].modules;
    assert_eq!(modules.len(), 1);
    assert!(matches!(&modules["disk"], ModuleAnswer::Judged { cluster, .. } if cluster == "Files"));
}

#[test]
fn a_refused_edit_reports_its_problems_and_keeps_nothing() {
    let workbook = workbook();
    let refused = record(
        &workbook,
        &Answers::new(),
        judge("disk", "Storage", &["route:nope", "module:app"]),
    )
    .unwrap_err();
    let rules: Vec<Rule> = refused.problems.iter().map(|p| p.rule).collect();
    assert_eq!(rules, [Rule::UnknownHandle, Rule::ModuleCited]);
    let unknown = record(
        &workbook,
        &Answers::new(),
        judge("ghost", "Storage", &["route:r-impl"]),
    )
    .unwrap_err();
    assert_eq!(unknown.problems[0].rule, Rule::UnknownSubject);
}

#[test]
fn a_judgment_is_kept_with_a_warning_when_its_citations_never_touch_the_module() {
    let recorded = record(
        &workbook(),
        &Answers::new(),
        judge("store", "Storage", &["route:r-write"]),
    )
    .unwrap();
    assert_eq!(recorded.warnings.len(), 1);
    assert_eq!(recorded.warnings[0].rule, Rule::CitationOffSubject);
}

#[test]
fn problems_elsewhere_in_the_answers_do_not_block_an_unrelated_edit() {
    let workbook = workbook();
    let mut answers = Answers::new();
    answers
        .entry(PieceId::module("app"))
        .or_default()
        .modules
        .insert(
            "app".into(),
            ModuleAnswer::Deferred {
                reason: String::new(),
            },
        );
    assert!(
        record(
            &workbook,
            &answers,
            judge("disk", "Storage", &["route:r-impl"])
        )
        .is_ok()
    );
}

#[test]
fn relationships_get_numbered_identifiers_in_their_piece_and_can_be_withdrawn() {
    let workbook = workbook();
    let one = record(
        &workbook,
        &Answers::new(),
        relate("routes/app+disk", &["route:r-wire"]),
    )
    .unwrap();
    assert_eq!(
        one.subject,
        Subject::Relationship("routes/app+disk#1".into())
    );
    let two = record(
        &workbook,
        &one.answers,
        relate("routes/app+disk", &["route:r-wire", "fact:f-construct"]),
    )
    .unwrap();
    assert_eq!(
        two.subject,
        Subject::Relationship("routes/app+disk#2".into())
    );
    let withdrawn = record(
        &workbook,
        &two.answers,
        Edit::Withdraw {
            relationship: "routes/app+disk#1".into(),
        },
    )
    .unwrap();
    let left: Vec<&String> = withdrawn.answers[&PieceId("routes/app+disk".into())]
        .relationships
        .keys()
        .collect();
    assert_eq!(left, ["routes/app+disk#2"]);
    let again = record(
        &workbook,
        &withdrawn.answers,
        relate("routes/app+disk", &["route:r-wire"]),
    )
    .unwrap();
    assert_eq!(
        again.subject,
        Subject::Relationship("routes/app+disk#3".into())
    );
    assert!(
        record(
            &workbook,
            &again.answers,
            Edit::Withdraw {
                relationship: "routes/app+disk#9".into()
            }
        )
        .is_err()
    );
}

#[test]
fn relationships_are_recorded_only_in_routes_pieces() {
    let refused = record(
        &workbook(),
        &Answers::new(),
        relate("module/app", &["route:r-wire"]),
    )
    .unwrap_err();
    assert_eq!(
        refused.problems[0].subject,
        Subject::Piece(PieceId::module("app"))
    );
}

#[test]
fn a_route_set_aside_goes_to_the_piece_that_holds_it() {
    let workbook = workbook();
    let edit = Edit::SetAside {
        route: "route:r-write".into(),
        reason: "Logging only.".into(),
    };
    let recorded = record(&workbook, &Answers::new(), edit).unwrap();
    assert_eq!(recorded.piece, PieceId("routes/app".into()));
    let missing = Edit::SetAside {
        route: "route:nope".into(),
        reason: "x".into(),
    };
    assert!(record(&workbook, &Answers::new(), missing).is_err());
}

#[test]
fn a_cluster_list_must_keep_every_cluster_a_judgment_names_and_a_judgment_must_use_a_listed_one() {
    let workbook = workbook();
    let judged = record(
        &workbook,
        &Answers::new(),
        judge("disk", "Storage", &["route:r-impl"]),
    )
    .unwrap();
    let dropped = record(
        &workbook,
        &judged.answers,
        Edit::Clusters(vec!["Program".into()]),
    )
    .unwrap_err();
    assert_eq!(dropped.problems[0].rule, Rule::UnlistedCluster);
    let listed = record(
        &workbook,
        &judged.answers,
        Edit::Clusters(vec!["Program".into(), "Storage".into()]),
    )
    .unwrap();
    let unlisted = record(
        &workbook,
        &listed.answers,
        judge("app", "Elsewhere", &["route:r-wire"]),
    )
    .unwrap_err();
    assert_eq!(unlisted.problems[0].rule, Rule::UnlistedCluster);
}

#[test]
fn stored_answers_read_back_with_missing_fields_as_empty() {
    let text = r#"{"modules":{"disk":{"decision":"deferred","reason":"later"}}}"#;
    let answers: PieceAnswers = serde_json::from_str(text).unwrap();
    assert!(
        answers.relationships.is_empty()
            && answers.set_aside.is_empty()
            && answers.clusters.is_none()
    );
    assert_eq!(
        answers.modules["disk"],
        ModuleAnswer::Deferred {
            reason: "later".into()
        }
    );
}

#[test]
fn the_rest_of_a_routes_piece_can_be_set_aside_at_once_keeping_cited_and_earlier_routes() {
    let mut graph = testing::graph();
    let extra = graph.routes[&project_graph::RouteId("r-wire".into())].clone();
    graph
        .routes
        .insert(project_graph::RouteId("r-wire-2".into()), extra.clone());
    graph
        .routes
        .insert(project_graph::RouteId("r-wire-3".into()), extra);
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let piece = PieceId("routes/app+disk".into());
    let related = record(
        &workbook,
        &Answers::new(),
        relate("routes/app+disk", &["route:r-wire"]),
    )
    .unwrap();
    let earlier = Edit::SetAside {
        route: "route:r-wire-2".into(),
        reason: "Earlier reason.".into(),
    };
    let earlier = record(&workbook, &related.answers, earlier).unwrap();
    let rest = Edit::SetAsideRest {
        piece: piece.clone(),
        reason: "Same wiring again.".into(),
    };
    let rest = record(&workbook, &earlier.answers, rest).unwrap();
    let set_aside = &rest.answers[&piece].set_aside;
    assert_eq!(set_aside.len(), 2);
    assert_eq!(set_aside["route:r-wire-2"], "Earlier reason.");
    assert_eq!(set_aside["route:r-wire-3"], "Same wiring again.");
    let empty = Edit::SetAsideRest {
        piece: piece.clone(),
        reason: " ".into(),
    };
    assert!(record(&workbook, &rest.answers, empty).is_err());
    let wrong = Edit::SetAsideRest {
        piece: PieceId::module("app"),
        reason: "x".into(),
    };
    assert!(record(&workbook, &rest.answers, wrong).is_err());
}

fn fixed_workbook() -> Workbook {
    present(
        &testing::graph(),
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::fixed(
                vec!["Program".into(), "Storage".into()],
                Default::default(),
            )
            .unwrap(),
        },
    )
}

#[test]
fn with_a_fixed_list_recording_a_cluster_list_is_refused() {
    let refused = record(
        &fixed_workbook(),
        &Answers::new(),
        Edit::Clusters(vec!["Other".into()]),
    )
    .unwrap_err();
    assert_eq!(refused.problems.len(), 1);
    assert_eq!(refused.problems[0].rule, Rule::FixedClusterList);
}

#[test]
fn with_a_fixed_list_a_judgment_must_name_a_listed_cluster() {
    let refused = record(
        &fixed_workbook(),
        &Answers::new(),
        judge("disk", "Files", &["route:r-impl"]),
    )
    .unwrap_err();
    assert_eq!(refused.problems[0].rule, Rule::UnlistedCluster);
    record(
        &fixed_workbook(),
        &Answers::new(),
        judge("disk", "Storage", &["route:r-impl"]),
    )
    .unwrap();
}

#[test]
fn an_upward_use_is_shown_when_either_module_is_judged() {
    // disk uses store. With store in Program, above disk's Storage, the use
    // points up.
    let workbook = fixed_workbook();
    let disk_first = record(
        &workbook,
        &Answers::new(),
        judge("disk", "Storage", &["route:r-impl"]),
    )
    .unwrap();
    assert!(disk_first.warnings.is_empty());
    let then_store = record(
        &workbook,
        &disk_first.answers,
        judge("store", "Program", &["item:store::Store"]),
    )
    .unwrap();
    assert_eq!(rules(&then_store.warnings), [Rule::UpwardDependency]);
    assert_eq!(
        then_store.warnings[0].subject,
        Subject::Module("disk".into())
    );

    let store_first = record(
        &workbook,
        &Answers::new(),
        judge("store", "Program", &["item:store::Store"]),
    )
    .unwrap();
    let then_disk = record(
        &workbook,
        &store_first.answers,
        judge("disk", "Storage", &["route:r-impl"]),
    )
    .unwrap();
    assert_eq!(rules(&then_disk.warnings), [Rule::UpwardDependency]);
}

#[test]
fn recording_a_cluster_list_shows_the_upward_uses_it_creates() {
    let workbook = workbook();
    let mut answers = Answers::new();
    for (module, cluster, cite) in [
        ("disk", "Storage", "route:r-impl"),
        ("store", "Contracts", "item:store::Store"),
    ] {
        answers = record(&workbook, &answers, judge(module, cluster, &[cite]))
            .unwrap()
            .answers;
    }
    let up = record(
        &workbook,
        &answers,
        Edit::Clusters(vec!["Contracts".into(), "Storage".into()]),
    )
    .unwrap();
    assert_eq!(rules(&up.warnings), [Rule::UpwardDependency]);
    let down = record(
        &workbook,
        &answers,
        Edit::Clusters(vec!["Storage".into(), "Contracts".into()]),
    )
    .unwrap();
    assert!(down.warnings.is_empty());
}

#[test]
fn recording_an_other_role_warns_immediately_without_blocking_or_leaking_to_other_edits() {
    let workbook = workbook();
    let other = record(
        &workbook,
        &Answers::new(),
        Edit::Relate {
            piece: PieceId("routes/app+disk".into()),
            kind: "other:injected-through-program".into(),
            reason: "app passes disk unchanged.".into(),
            cite: vec!["route:r-wire".into()],
        },
    )
    .unwrap();
    assert_eq!(rules(&other.warnings), [Rule::OtherRelationshipKind]);
    assert_eq!(
        other.warnings[0].subject,
        Subject::OtherRole("injected-through-program".into())
    );
    assert!(
        other.warnings[0]
            .message
            .contains("wires followed by full-injection")
    );

    // An unrelated defined-role edit does not repeat the other-role warning.
    let normal = record(
        &workbook,
        &other.answers,
        Edit::Relate {
            piece: PieceId("routes/disk+store".into()),
            kind: "implements".into(),
            reason: "disk implements store.".into(),
            cite: vec!["route:r-impl".into(), "fact:f-impl".into()],
        },
    )
    .unwrap();
    assert!(normal.warnings.is_empty());
}

#[test]
fn a_set_aside_route_can_be_reopened_individually() {
    let workbook = workbook();
    let set = record(
        &workbook,
        &Answers::new(),
        Edit::SetAside {
            route: "route:r-write".into(),
            reason: "Mistake.".into(),
        },
    )
    .unwrap();
    assert!(
        set.answers[&PieceId("routes/app".into())]
            .set_aside
            .contains_key("route:r-write")
    );

    let reopened = record(
        &workbook,
        &set.answers,
        Edit::ReopenRoute {
            route: "route:r-write".into(),
        },
    )
    .unwrap();
    assert_eq!(reopened.piece, PieceId("routes/app".into()));
    assert_eq!(reopened.subject, Subject::Reopened("route:r-write".into()));
    assert!(
        reopened.answers[&PieceId("routes/app".into())]
            .set_aside
            .is_empty()
    );

    // Reopening a route that is not set aside or does not exist is refused.
    let again = record(
        &workbook,
        &reopened.answers,
        Edit::ReopenRoute {
            route: "route:r-write".into(),
        },
    )
    .unwrap_err();
    assert!(again.problems[0].message.contains("is not set aside"));

    let missing = record(
        &workbook,
        &reopened.answers,
        Edit::ReopenRoute {
            route: "route:nope".into(),
        },
    )
    .unwrap_err();
    assert!(
        missing.problems[0]
            .message
            .contains("is not a route in this graph")
    );
}

#[test]
fn a_pieces_set_aside_routes_can_be_reopened_by_reason_or_all_at_once() {
    let mut graph = testing::graph();
    let extra = graph.routes[&project_graph::RouteId("r-wire".into())].clone();
    graph
        .routes
        .insert(project_graph::RouteId("r-wire-2".into()), extra.clone());
    graph
        .routes
        .insert(project_graph::RouteId("r-wire-3".into()), extra);
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    let piece = PieceId("routes/app+disk".into());
    let answers = record(
        &workbook,
        &Answers::new(),
        Edit::SetAside {
            route: "route:r-wire".into(),
            reason: "Keep this reason.".into(),
        },
    )
    .unwrap()
    .answers;
    let answers = record(
        &workbook,
        &answers,
        Edit::SetAsideRest {
            piece: piece.clone(),
            reason: "Wrong reason.".into(),
        },
    )
    .unwrap()
    .answers;

    // Reopen only the "Wrong reason." group.
    let by_reason = record(
        &workbook,
        &answers,
        Edit::ReopenPiece {
            piece: piece.clone(),
            reason: Some("Wrong reason.".into()),
        },
    )
    .unwrap();
    assert_eq!(by_reason.subject, Subject::ReopenedPiece(piece.clone()));
    let remaining = &by_reason.answers[&piece].set_aside;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining["route:r-wire"], "Keep this reason.");

    // Mismatched reason and blank reason are refused.
    let mismatch = record(
        &workbook,
        &by_reason.answers,
        Edit::ReopenPiece {
            piece: piece.clone(),
            reason: Some("Wrong reason.".into()),
        },
    )
    .unwrap_err();
    assert!(
        mismatch.problems[0]
            .message
            .contains("is set aside with that reason")
    );
    let blank = record(
        &workbook,
        &by_reason.answers,
        Edit::ReopenPiece {
            piece: piece.clone(),
            reason: Some("   ".into()),
        },
    )
    .unwrap_err();
    assert_eq!(blank.problems[0].rule, Rule::EmptyText);

    // Reopen all remaining set-aside routes in the piece.
    let all = record(
        &workbook,
        &by_reason.answers,
        Edit::ReopenPiece {
            piece: piece.clone(),
            reason: None,
        },
    )
    .unwrap();
    assert!(all.answers[&piece].set_aside.is_empty());

    // Reopening again with nothing left is refused, as is a non-routes piece.
    let empty = record(
        &workbook,
        &all.answers,
        Edit::ReopenPiece {
            piece: piece.clone(),
            reason: None,
        },
    )
    .unwrap_err();
    assert!(
        empty.problems[0]
            .message
            .contains("has no set-aside routes")
    );
    let non_routes = record(
        &workbook,
        &all.answers,
        Edit::ReopenPiece {
            piece: PieceId::module("app"),
            reason: None,
        },
    )
    .unwrap_err();
    assert!(
        non_routes.problems[0]
            .message
            .contains("is not a routes piece")
    );
}

#[test]
fn edits_accept_map_route_ids_and_store_canonical_workbook_handles() {
    let mut graph = testing::graph();
    let write = graph.routes[&project_graph::RouteId("r-write".into())].clone();
    graph
        .routes
        .insert(project_graph::RouteId("route:8151".into()), write);
    let workbook = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    // Set aside using the map.toml ID (`route:8151`), stored as `route:route:8151`.
    let set = record(
        &workbook,
        &Answers::new(),
        Edit::SetAside {
            route: "route:8151".into(),
            reason: "Plumbing.".into(),
        },
    )
    .unwrap();
    assert_eq!(set.subject, Subject::SetAside("route:route:8151".into()));
    assert!(
        set.answers[&PieceId("routes/app".into())]
            .set_aside
            .contains_key("route:route:8151")
    );

    // Reopen using the map.toml ID (`route:8151`).
    let reopened = record(
        &workbook,
        &set.answers,
        Edit::ReopenRoute {
            route: "route:8151".into(),
        },
    )
    .unwrap();
    assert_eq!(
        reopened.subject,
        Subject::Reopened("route:route:8151".into())
    );
    assert!(
        reopened.answers[&PieceId("routes/app".into())]
            .set_aside
            .is_empty()
    );

    // Relate and Judge accept `route:8151` and normalize citations to `route:route:8151`.
    let related = record(
        &workbook,
        &reopened.answers,
        Edit::Relate {
            piece: PieceId("routes/app".into()),
            kind: "incidental".into(),
            reason: "File write.".into(),
            cite: vec!["route:8151".into()],
        },
    )
    .unwrap();
    assert_eq!(
        related.answers[&PieceId("routes/app".into())].relationships["routes/app#1"].cite,
        ["route:route:8151"]
    );
    let judged = record(
        &workbook,
        &related.answers,
        judge("app", "Program", &["route:8151"]),
    )
    .unwrap();
    assert!(matches!(
        &judged.answers[&PieceId::module("app")].modules["app"],
        ModuleAnswer::Judged { cite, .. } if cite == &["route:route:8151"]
    ));
}

fn rules(findings: &[Finding]) -> Vec<Rule> {
    findings.iter().map(|f| f.rule).collect()
}

#[test]
fn edits_refuse_local_paths_and_expanded_variables_including_skip_rest_while_reopen_cleans_up() {
    let workbook = workbook();
    let local_paths = vec!["/srv/wb".to_string(), "/Users/sam".to_string()];
    let expanded_path = "Reads /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin.";

    let base = record_with_local_paths(
        &workbook,
        &Answers::new(),
        Edit::Clusters(vec!["Program".into(), "Storage".into()]),
        &local_paths,
    )
    .unwrap()
    .answers;

    // Judge refuses local paths in concern and reason.
    let bad_concern = record_with_local_paths(
        &workbook,
        &base,
        Edit::Judge {
            module: "disk".into(),
            concern: "Stores files under /home/devuser/data.".into(),
            kind: "effect".into(),
            cluster: "Storage".into(),
            reason: "Clean reason.".into(),
            cite: vec!["route:r-impl".into()],
        },
        &local_paths,
    )
    .unwrap_err();
    assert_eq!(rules(&bad_concern.problems), [Rule::LocalPathInText]);
    assert!(bad_concern.problems[0].message.contains("--concern-file -"));

    let bad_reason = record_with_local_paths(
        &workbook,
        &base,
        Edit::Judge {
            module: "disk".into(),
            concern: "Clean concern.".into(),
            kind: "effect".into(),
            cluster: "Storage".into(),
            reason: expanded_path.into(),
            cite: vec!["route:r-impl".into()],
        },
        &local_paths,
    )
    .unwrap_err();
    assert_eq!(rules(&bad_reason.problems), [Rule::LocalPathInText]);
    assert!(bad_reason.problems[0].message.contains("--reason-file -"));

    // Defer, Relate, SetAside, SetAsideRest, and Clusters refuse local paths.
    for edit in [
        Edit::Defer {
            module: "store".into(),
            reason: "See /srv/wb/pieces.".into(),
        },
        Edit::Relate {
            piece: PieceId("routes/app+disk".into()),
            kind: "direct-use".into(),
            reason: expanded_path.into(),
            cite: vec!["route:r-wire".into()],
        },
        Edit::SetAside {
            route: "route:r-write".into(),
            reason: "From /Users/sam/project.".into(),
        },
        Edit::SetAsideRest {
            piece: PieceId("routes/app".into()),
            reason: "From /tmp/scratch/foo.".into(),
        },
        Edit::Clusters(vec!["Program".into(), "/workspace/app".into()]),
    ] {
        let err = record_with_local_paths(&workbook, &base, edit, &local_paths).unwrap_err();
        assert_eq!(rules(&err.problems), [Rule::LocalPathInText]);
    }

    // An existing polluted set-aside entry can still be reopened by its exact reason.
    let mut polluted = base.clone();
    polluted
        .entry(PieceId("routes/app".into()))
        .or_default()
        .set_aside
        .insert("route:r-write".into(), expanded_path.into());
    let cleaned = record_with_local_paths(
        &workbook,
        &polluted,
        Edit::ReopenPiece {
            piece: PieceId("routes/app".into()),
            reason: Some(expanded_path.into()),
        },
        &local_paths,
    )
    .unwrap();
    assert!(
        cleaned.answers[&PieceId("routes/app".into())]
            .set_aside
            .is_empty()
    );
}
