use super::*;
use crate::answers::{ModuleAnswer, PieceAnswers, RelationshipAnswer};
use crate::testing;
use crate::workbook::{ByteOffsets, ClusterPlan, Presentation, present};
use project_graph::{
    BuildUnit, Dispatch, Endpoint, Fact, FactId, FactKind, GraphId, Hop, Item, ItemId, ItemKind,
    Module, ModuleId, ProjectGraph, Route, RouteEnd, RouteId, SourceSpan, Support, UnitId,
    Visibility,
};
use std::collections::BTreeMap;

fn present_graph(graph: &ProjectGraph, clusters: &ClusterPlan) -> Workbook {
    present(
        graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters,
        },
    )
}

fn full_answers() -> Answers {
    let mut answers = Answers::new();
    answers.insert(
        PieceId::clusters(),
        PieceAnswers {
            clusters: Some(vec!["Program".into(), "Storage".into()]),
            ..Default::default()
        },
    );
    answers.insert(
        PieceId::module("app"),
        PieceAnswers {
            modules: BTreeMap::from([(
                "app".into(),
                ModuleAnswer::Judged {
                    concern: "Composes the program.".into(),
                    kind: "composition".into(),
                    cluster: "Program".into(),
                    reason: "Constructs the store.".into(),
                    cite: vec!["route:r-wire".into()],
                },
            )]),
            ..Default::default()
        },
    );
    answers.insert(
        PieceId::module("disk"),
        PieceAnswers {
            modules: BTreeMap::from([(
                "disk".into(),
                ModuleAnswer::Judged {
                    concern: "Keeps records in files.".into(),
                    kind: "effect".into(),
                    cluster: "Storage".into(),
                    reason: "Implements Store.".into(),
                    cite: vec!["route:r-impl".into(), "fact:f-impl".into()],
                },
            )]),
            ..Default::default()
        },
    );
    answers.insert(
        PieceId::module("store"),
        PieceAnswers {
            modules: BTreeMap::from([(
                "store".into(),
                ModuleAnswer::Deferred {
                    reason: "Only one item is visible.".into(),
                },
            )]),
            ..Default::default()
        },
    );
    answers.insert(
        PieceId("routes/disk+store".into()),
        PieceAnswers {
            relationships: BTreeMap::from([(
                "routes/disk+store#1".into(),
                RelationshipAnswer {
                    kind: "implements".into(),
                    reason: "DiskStore implements Store.".into(),
                    cite: vec!["route:r-impl".into(), "fact:f-impl".into()],
                },
            )]),
            ..Default::default()
        },
    );
    answers.insert(
        PieceId("routes/app+disk".into()),
        PieceAnswers {
            relationships: BTreeMap::from([(
                "routes/app+disk#1".into(),
                RelationshipAnswer {
                    kind: "full-injection".into(),
                    reason: "app constructs DiskStore.".into(),
                    cite: vec!["route:r-wire".into()],
                },
            )]),
            ..Default::default()
        },
    );
    answers.insert(
        PieceId("routes/app".into()),
        PieceAnswers {
            set_aside: BTreeMap::from([("route:r-write".into(), "Routine file write.".into())]),
            ..Default::default()
        },
    );
    answers
}

#[test]
fn same_graph_at_another_commit_reuses_every_answer_and_matches_questions() {
    let old_graph = testing::graph();
    let mut new_graph = testing::graph();
    new_graph.id = GraphId("fixture@2".into());
    new_graph.build.source_revision = "def456".into();
    // Simulate a doc-comment edit shifting source byte spans without changing
    // modules, routes, or facts.
    for item in new_graph.items.values_mut() {
        if let Some(span) = &mut item.declaration {
            *span = SourceSpan {
                file: span.file.clone(),
                bytes: (span.bytes.start + 40)..(span.bytes.end + 40),
            };
        }
    }

    let old_wb = present_graph(&old_graph, &ClusterPlan::proposed());
    let new_wb = present_graph(&new_graph, &ClusterPlan::proposed());
    let old_answers = full_answers();

    let carried = carry_over(&new_wb, &old_answers, &[]);
    assert_eq!(carried.copied, 7);
    assert!(carried.dropped.is_empty(), "{:?}", carried.dropped);
    assert!(same_questions(&old_wb, &new_wb));
    assert!(all_done(&new_wb, &carried.answers));
    assert!(checking::assemble(&new_wb, &carried.answers).is_ok());
}

#[test]
fn changed_graph_drops_stale_answers_and_keeps_valid_ones() {
    let old_graph = testing::graph();
    let mut new_graph = testing::graph();
    new_graph.id = GraphId("fixture@2".into());
    // Remove `r-write` (stale set-aside) and `r-wire` (stale relationship & app citation).
    new_graph.routes.remove(&RouteId("r-write".into()));
    new_graph.routes.remove(&RouteId("r-wire".into()));

    let old_wb = present_graph(&old_graph, &ClusterPlan::proposed());
    let new_wb = present_graph(&new_graph, &ClusterPlan::proposed());
    let old_answers = full_answers();

    let carried = carry_over(&new_wb, &old_answers, &[]);
    assert!(!same_questions(&old_wb, &new_wb));
    // Kept: clusters, disk, store, routes/disk+store#1 (4 answers).
    // Dropped: app (cites r-wire), routes/app+disk#1 (piece removed & cites r-wire),
    //          route:r-write (not a route in new graph) (3 answers).
    assert_eq!(carried.copied, 4);
    assert_eq!(carried.dropped.len(), 3, "{:?}", carried.dropped);
    assert!(carried.dropped.iter().any(|d| {
        d.subject == Subject::Module("app".into())
            && d.reasons.iter().any(|r| r.contains("route:r-wire"))
    }));
    assert!(carried.dropped.iter().any(|d| {
        d.subject == Subject::Relationship("routes/app+disk#1".into())
            && d.reasons.iter().any(|r| r.contains("not a routes piece"))
    }));
    assert!(carried.dropped.iter().any(|d| {
        d.subject == Subject::SetAside("route:r-write".into())
            && d.reasons.iter().any(|r| r.contains("not a route"))
    }));
    // Surviving answers pass checking cleanly.
    assert!(
        checking::review(&new_wb, &carried.answers)
            .problems
            .is_empty()
    );
}

#[test]
fn added_module_or_route_makes_same_questions_false_while_copying_existing_answers() {
    let old_graph = testing::graph();
    let mut new_graph = testing::graph();
    new_graph.id = GraphId("fixture@2".into());
    new_graph.modules.insert(
        ModuleId("metrics".into()),
        Module {
            name: "metrics".into(),
            root: "crates/metrics".into(),
        },
    );
    new_graph.units.insert(
        UnitId("metrics/lib".into()),
        BuildUnit {
            module: ModuleId("metrics".into()),
            target: "lib".into(),
            settings: BTreeMap::new(),
        },
    );
    new_graph.items.insert(
        ItemId("metrics::record".into()),
        Item {
            module: ModuleId("metrics".into()),
            name: "record".into(),
            kind: ItemKind::Function,
            visibility: Visibility::Exported,
            signature: None,
            declaration: None,
        },
    );
    new_graph.facts.insert(
        FactId("f-metrics".into()),
        Fact {
            unit: UnitId("app/lib".into()),
            subject: Endpoint::Item(ItemId("app::main".into())),
            kind: FactKind::Call(Dispatch::Direct),
            object: Endpoint::Item(ItemId("metrics::record".into())),
            site: None,
        },
    );
    new_graph.routes.insert(
        RouteId("r-metrics".into()),
        Route {
            use_sites: vec![],
            origin: Endpoint::Item(ItemId("metrics::record".into())),
            hops: vec![Hop {
                to: Endpoint::Item(ItemId("app::main".into())),
                facts: vec![FactId("f-metrics".into())],
                support: Support::Established,
            }],
            end: RouteEnd::ReachedUse,
        },
    );

    let old_wb = present_graph(&old_graph, &ClusterPlan::proposed());
    let new_wb = present_graph(&new_graph, &ClusterPlan::proposed());
    let carried = carry_over(&new_wb, &full_answers(), &[]);
    assert_eq!(carried.copied, 7);
    assert!(carried.dropped.is_empty());
    assert!(!same_questions(&old_wb, &new_wb));
    assert!(!all_done(&new_wb, &carried.answers));
}

#[test]
fn old_answers_failing_checks_including_local_paths_are_dropped_with_reasons() {
    let graph = testing::graph();
    let new_wb = present_graph(&graph, &ClusterPlan::proposed());
    let mut old_answers = full_answers();

    // Pollute one relationship with an expanded `$PATH`, one module with `/home/`,
    // and one set-aside with the old workbook folder.
    old_answers
        .get_mut(&PieceId("routes/app+disk".into()))
        .unwrap()
        .relationships
        .get_mut("routes/app+disk#1")
        .unwrap()
        .reason = "Reads /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin.".into();
    old_answers
        .get_mut(&PieceId::module("store"))
        .unwrap()
        .modules
        .insert(
            "store".into(),
            ModuleAnswer::Deferred {
                reason: "Checked /home/devuser/work/store.".into(),
            },
        );
    old_answers
        .get_mut(&PieceId("routes/app".into()))
        .unwrap()
        .set_aside
        .insert(
            "route:r-write".into(),
            "Copied from /srv/old-workbook/pieces/001.txt.".into(),
        );

    let local_paths = vec!["/srv/old-workbook".to_string()];
    let carried = carry_over(&new_wb, &old_answers, &local_paths);
    assert_eq!(carried.copied, 4);
    assert_eq!(carried.dropped.len(), 3, "{:?}", carried.dropped);
    assert!(carried.dropped.iter().any(|d| {
        d.subject == Subject::Relationship("routes/app+disk#1".into())
            && d.reasons
                .iter()
                .any(|r| r.contains("expanded environment variable"))
    }));
    assert!(carried.dropped.iter().any(|d| {
        d.subject == Subject::Module("store".into())
            && d.reasons.iter().any(|r| r.contains("/home/"))
    }));
    assert!(carried.dropped.iter().any(|d| {
        d.subject == Subject::SetAside("route:r-write".into())
            && d.reasons.iter().any(|r| r.contains("/srv/old-workbook"))
    }));
    assert!(
        checking::review_with_local_paths(&new_wb, &carried.answers, &local_paths)
            .problems
            .is_empty()
    );
}
