use super::*;
use project_map::example::sharsheret;
use project_map::*;

fn module(review: Review<ModuleDescription>) -> MapModule {
    MapModule {
        status: Status::Observed,
        name: "ignored".into(),
        repository: None,
        surface: vec![],
        description: review,
    }
}

fn judged_module(kind: ModuleKind, layer: &str) -> MapModule {
    module(Review::Judged {
        judgment: ModuleDescription {
            concern: "A concern.".into(),
            kind,
            layer: Some(LayerName(layer.into())),
        },
        reason: "Because.".into(),
        primary: CitationId("fact".into()),
        supporting: vec![],
    })
}

/// A map with an unreviewed module, an unlisted layer, an unreviewed
/// dependency, a role the reviewer named, and a deferred route that leaves
/// the project and stops.
fn mixed_map() -> ProjectMap {
    let fact = CitationId("fact".into());
    ProjectMap {
        project: "p".into(),
        source: Some(MapSource {
            graph_id: GraphId("g".into()),
            source_revision: SourceRevision("r".into()),
            target: "t".into(),
            configuration: "c".into(),
        }),
        layers: Layers::new(vec![LayerName("Core".into())]).unwrap(),
        modules: BTreeMap::from([
            (
                ModuleId("core".into()),
                judged_module(ModuleKind::Logic, "Core"),
            ),
            (
                ModuleId("stray".into()),
                judged_module(ModuleKind::Effect, "Elsewhere"),
            ),
            (ModuleId("new".into()), module(Review::Unreviewed)),
        ]),
        dependencies: BTreeMap::from([
            (
                DependencyId {
                    from: ModuleId("new".into()),
                    to: ModuleId("core".into()),
                },
                MapDependency {
                    status: Status::Observed,
                    evidence: vec![fact.clone()],
                    description: Review::Unreviewed,
                },
            ),
            (
                DependencyId {
                    from: ModuleId("stray".into()),
                    to: ModuleId("core".into()),
                },
                MapDependency {
                    status: Status::Observed,
                    evidence: vec![fact.clone()],
                    description: Review::Judged {
                        judgment: RouteDescription {
                            role: UseRole::DirectUse,
                            other_roles: vec![UseRole::Other("logs through".into())],
                        },
                        reason: "Calls and logs.".into(),
                        primary: fact.clone(),
                        supporting: vec![],
                    },
                },
            ),
        ]),
        routes: BTreeMap::from([(
            RouteId("open".into()),
            MapRoute {
                status: Status::Observed,
                use_sites: Vec::new(),
                origin: RoutePoint::Project(ProjectPoint {
                    module: ModuleId("core".into()),
                    item: Some("Store".into()),
                }),
                hops: vec![
                    MapHop {
                        to: HopTarget::Outside(OutsidePoint::External("tokio".into())),
                        evidence: vec![fact.clone()],
                        support: HopSupport::Possible {
                            condition: Some("async build".into()),
                        },
                        role: None,
                    },
                    MapHop {
                        to: HopTarget::Project {
                            point: ProjectPoint {
                                module: ModuleId("new".into()),
                                item: None,
                            },
                            link: HopLink::FromOutside,
                        },
                        evidence: vec![fact.clone()],
                        support: HopSupport::Established,
                        role: None,
                    },
                ],
                end: MapRouteEnd::Stopped {
                    at: vec![fact.clone()],
                    reason: "Unknown receiver.".into(),
                },
                description: Review::Deferred {
                    reason: "Needs the receiver.".into(),
                },
            },
        )]),
        evidence: BTreeMap::from([(
            fact,
            MapEvidence {
                kind: EvidenceKind::Source,
                build_unit: Some(UnitId("core/lib".into())),
                summary: "core defines Store.".into(),
                location: Some(Location {
                    file: SourcePath("src/lib.rs".into()),
                    bytes: 10..20,
                }),
            },
        )]),
        coverage_gaps: vec![],
    }
}

fn crate_named<'a>(view: &'a View, name: &str) -> &'a Crate {
    view.crates.iter().find(|c| c.name == name).expect(name)
}

#[test]
fn the_example_keeps_every_module_dependency_and_route() {
    let view = view(&sharsheret());
    assert_eq!(
        (view.crates.len(), view.edges.len(), view.routes.len()),
        (12, 23, 11)
    );
    assert_eq!(view.layers, ["Program", "Map", "Evaluation", "Evidence"]);
    assert!(view.crates.iter().all(|c| c.review.status == "judged"));
    let programs: Vec<&str> = view
        .crates
        .iter()
        .filter(|c| c.program)
        .map(|c| c.name.as_str())
        .collect();
    assert!(programs.is_empty(), "{programs:?}");
}

#[test]
fn surface_items_carry_the_modules_that_use_them() {
    let mut map = mixed_map();
    let core = map.modules.get_mut(&ModuleId("core".into())).unwrap();
    core.surface = ["Used", "Unused"]
        .into_iter()
        .map(|name| project_map::SurfaceItem {
            name: name.into(),
            kind: ItemKind::Type,
            signature: None,
            declaration: None,
            used_by: if name == "Used" {
                vec![ModuleId("new".into()), ModuleId("stray".into())]
            } else {
                vec![]
            },
        })
        .collect();
    let view = view(&map);
    let users: Vec<(&str, &[String])> = crate_named(&view, "core")
        .surface
        .iter()
        .map(|item| (item.name.as_str(), item.used_by.as_slice()))
        .collect();
    assert_eq!(
        users,
        [
            ("Used", &["new".to_string(), "stray".to_string()][..]),
            ("Unused", &[][..]),
        ]
    );
}

/// A route that carries `Thing` from `a` through the listed modules.
fn route_through(modules: &[&str], description: Review<RouteDescription>) -> MapRoute {
    let fact = CitationId("fact".into());
    let hops = modules
        .iter()
        .enumerate()
        .map(|(index, module)| MapHop {
            to: HopTarget::Project {
                point: ProjectPoint {
                    module: ModuleId((*module).into()),
                    item: None,
                },
                link: if index == 0 {
                    HopLink::ReceiverUsesSender
                } else {
                    HopLink::SenderUsesReceiver
                },
            },
            evidence: vec![fact.clone()],
            support: HopSupport::Established,
            role: Some(if index == 0 {
                UseRole::Wires
            } else {
                UseRole::SuppliesInput
            }),
        })
        .collect();
    MapRoute {
        status: Status::Observed,
        use_sites: vec![fact.clone()],
        origin: RoutePoint::Project(ProjectPoint {
            module: ModuleId("a".into()),
            item: Some("Thing".into()),
        }),
        hops,
        end: MapRouteEnd::ReachedUse,
        description,
    }
}

fn judged_route(role: UseRole) -> Review<RouteDescription> {
    Review::Judged {
        judgment: RouteDescription {
            role,
            other_roles: vec![],
        },
        reason: "Because.".into(),
        primary: CitationId("fact".into()),
        supporting: vec![],
    }
}

#[test]
fn judged_wiring_and_injections_that_cross_modules_are_traced() {
    let mut map = mixed_map();
    map.routes = BTreeMap::from([
        (
            RouteId("full".into()),
            route_through(&["b", "c"], judged_route(UseRole::FullInjection)),
        ),
        (
            RouteId("adapted".into()),
            route_through(&["b", "c"], judged_route(UseRole::AdaptedInjection)),
        ),
        (
            RouteId("wired".into()),
            route_through(&["b"], judged_route(UseRole::Wires)),
        ),
        (
            RouteId("in-one-module".into()),
            route_through(&[], judged_route(UseRole::FullInjection)),
        ),
        (
            RouteId("direct".into()),
            route_through(&["b", "c"], judged_route(UseRole::DirectUse)),
        ),
        (
            RouteId("supplied".into()),
            route_through(&["b", "c"], judged_route(UseRole::SuppliesInput)),
        ),
        (
            RouteId("unreviewed".into()),
            route_through(&["b", "c"], Review::Unreviewed),
        ),
    ]);
    let view = view(&map);
    let traced: Vec<&str> = view
        .routes
        .iter()
        .filter(|r| r.injection)
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(traced, ["adapted", "full", "wired"]);
    let route = view.routes.iter().find(|r| r.id == "full").unwrap();
    assert_eq!(route.modules, ["a", "b", "c"]);
    assert_eq!(
        (route.carry.as_str(), route.first_role.as_str()),
        ("Thing", "wires")
    );
}

#[test]
fn a_contract_groups_its_implementations_in_the_same_layer() {
    let view = view(&sharsheret());
    assert_eq!(view.groups.current, view.groups.planned);
    assert_eq!(
        view.groups.current,
        BTreeMap::from([
            (
                "graph-evaluator".to_string(),
                vec![
                    "graph-evaluator-llm".to_string(),
                    "graph-evaluator-manual".to_string()
                ]
            ),
            (
                "project-graph".to_string(),
                vec![
                    "project-graph-rust".to_string(),
                    "project-graph-typescript".to_string()
                ]
            ),
        ])
    );
}

#[test]
fn modules_without_a_listed_layer_go_to_the_unassigned_band() {
    let view = view(&mixed_map());
    assert_eq!(view.layers, ["Core", UNASSIGNED_LAYER]);
    let new = crate_named(&view, "new");
    assert_eq!(
        (new.kind.as_str(), new.layer.as_str()),
        ("unreviewed", UNASSIGNED_LAYER)
    );
    assert_eq!(new.review.status, "unreviewed");
    assert_eq!(crate_named(&view, "stray").layer, UNASSIGNED_LAYER);
    assert_eq!(crate_named(&view, "core").layer, "Core");
}

#[test]
fn a_dependency_keeps_its_review_status_and_named_roles() {
    let view = view(&mixed_map());
    let unreviewed = view.edges.iter().find(|e| e.from == "new").unwrap();
    assert_eq!(unreviewed.roles, ["unreviewed"]);
    assert_eq!(unreviewed.review.status, "unreviewed");
    let named = view.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(named.roles, ["uses", "other"]);
    assert_eq!(named.other_roles, ["logs through"]);
    assert_eq!(named.review.primary.as_deref(), Some("fact"));
}

#[test]
fn a_deferred_route_keeps_its_possible_hop_external_point_and_stop() {
    let view = view(&mixed_map());
    let route = &view.routes[0];
    assert!(!route.injection);
    assert_eq!(route.modules, ["core", "new"]);
    assert_eq!(route.carry, "Store");
    assert_eq!(route.first_role, "unreviewed");
    assert_eq!(route.hops[0].to.module, None);
    assert_eq!(route.hops[0].to.label, "tokio (external)");
    assert_eq!(route.hops[0].support, "possible");
    assert_eq!(route.hops[0].condition.as_deref(), Some("async build"));
    assert_eq!(route.hops[1].support, "established");
    assert!(!route.end.reached);
    assert_eq!(route.end.at, ["fact"]);
    assert_eq!(route.end.reason.as_deref(), Some("Unknown receiver."));
    let review = &view.route_reviews[route.review];
    assert_eq!(review.status, "set_aside");
    assert_eq!(review.reason.as_deref(), Some("Needs the receiver."));
}

#[test]
fn evidence_keeps_its_build_unit_and_location() {
    let view = view(&mixed_map());
    let fact = &view.evidence["fact"];
    assert_eq!(fact.unit.as_deref(), Some("core/lib"));
    let location = fact.location.as_ref().unwrap();
    assert_eq!(
        (location.file.as_str(), location.start, location.end),
        ("src/lib.rs", 10, 20)
    );
}

#[test]
fn a_proposed_hop_is_marked_proposed() {
    let view = view(&sharsheret());
    let route = view
        .routes
        .iter()
        .find(|r| r.id == project_map::example::PROPOSED_ROUTE)
        .unwrap();
    assert!(route.hops.iter().all(|hop| hop.support == "proposed"));
    assert!(route.hops.iter().all(|hop| hop.condition.is_none()));
}

#[test]
fn the_source_build_is_kept_and_a_map_without_one_has_none() {
    let mut map = mixed_map();
    let source = view(&map).meta.source.expect("the fixture has a source");
    assert_eq!(
        [
            source.graph_id,
            source.revision,
            source.target,
            source.configuration
        ],
        ["g", "r", "t", "c"]
    );
    map.source = None;
    assert!(view(&map).meta.source.is_none());
}

#[test]
fn each_part_keeps_its_status_and_each_note_its_kind() {
    let mut map = mixed_map();
    map.modules.get_mut(&ModuleId("new".into())).unwrap().status = Status::ProposedAddition;
    map.modules
        .get_mut(&ModuleId("stray".into()))
        .unwrap()
        .status = Status::ProposedRemoval;
    for dependency in map.dependencies.values_mut() {
        dependency.status = Status::ProposedAddition;
    }
    map.routes.get_mut(&RouteId("open".into())).unwrap().status = Status::ProposedRemoval;
    map.evidence.insert(
        CitationId("note".into()),
        MapEvidence {
            kind: EvidenceKind::Proposal,
            build_unit: None,
            summary: "Why.".into(),
            location: None,
        },
    );
    let view = view(&map);
    let statuses: Vec<(&str, &str)> = view
        .crates
        .iter()
        .map(|c| (c.name.as_str(), c.status))
        .collect();
    assert_eq!(
        statuses,
        [
            ("core", "observed"),
            ("new", "addition"),
            ("stray", "removal")
        ]
    );
    assert!(
        view.edges
            .iter()
            .all(|e| e.status == "addition" && e.update.is_none())
    );
    assert_eq!(view.routes[0].status, "removal");
    assert_eq!(view.evidence["fact"].kind, "source");
    assert_eq!(view.evidence["note"].kind, "proposal");
}

#[test]
fn an_update_keeps_the_part_in_code_and_lists_what_changes() {
    let mut map = mixed_map();
    let core = map.modules.get_mut(&ModuleId("core".into())).unwrap();
    let mut proposed = core.description.clone();
    if let Review::Judged { judgment, .. } = &mut proposed {
        judgment.kind = ModuleKind::Effect;
        judgment.layer = Some(LayerName("Elsewhere".into()));
    }
    core.status = Status::ProposedUpdate { proposed };
    let stray = DependencyId {
        from: ModuleId("stray".into()),
        to: ModuleId("core".into()),
    };
    let dependency = map.dependencies.get_mut(&stray).unwrap();
    dependency.status = Status::ProposedUpdate {
        proposed: Review::Deferred {
            reason: "Unsure.".into(),
        },
    };
    let view = view(&map);
    let core = crate_named(&view, "core");
    assert_eq!((core.status, core.kind.as_str()), ("update", "logic"));
    let update = core.update.as_ref().expect("an update");
    assert_eq!(update.kind, "effect");
    // "Elsewhere" is not a listed layer, so the module would be unassigned.
    assert_eq!(update.layer, UNASSIGNED_LAYER);
    let changes: Vec<(&str, &str, &str)> = update
        .changes
        .iter()
        .map(|c| (c.field, c.before.as_str(), c.after.as_str()))
        .collect();
    assert_eq!(
        changes,
        [
            ("kind", "logic", "effect"),
            ("layer", "Core", UNASSIGNED_LAYER)
        ]
    );
    let edge = view.edges.iter().find(|e| e.from == "stray").unwrap();
    let update = edge.update.as_ref().expect("an update");
    assert_eq!(update.roles, ["unreviewed"]);
    let changes: Vec<(&str, &str, &str)> = update
        .changes
        .iter()
        .map(|c| (c.field, c.before.as_str(), c.after.as_str()))
        .collect();
    assert_eq!(
        changes,
        [
            ("roles", "direct use, other: logs through", ""),
            ("review", "judged", "deferred")
        ]
    );
}

/// A contract `port` and an `adapter` in one layer, the adapter's dependency
/// on the port judged with `role` and marked with `status`.
fn port_and_adapter(role: UseRole, status: Status<RouteDescription>) -> ProjectMap {
    let mut map = mixed_map();
    map.layers = Layers::new(vec![LayerName("Core".into())]).unwrap();
    map.modules = BTreeMap::from([
        (
            ModuleId("port".into()),
            judged_module(ModuleKind::Contract, "Core"),
        ),
        (
            ModuleId("adapter".into()),
            judged_module(ModuleKind::Effect, "Core"),
        ),
    ]);
    map.dependencies = BTreeMap::from([(
        DependencyId {
            from: ModuleId("adapter".into()),
            to: ModuleId("port".into()),
        },
        MapDependency {
            status,
            evidence: vec![CitationId("fact".into())],
            description: Review::Judged {
                judgment: RouteDescription {
                    role,
                    other_roles: vec![],
                },
                reason: "Because.".into(),
                primary: CitationId("fact".into()),
                supporting: vec![],
            },
        },
    )]);
    map.routes = BTreeMap::new();
    map
}

#[test]
fn each_view_groups_by_what_it_shows() {
    let grouped = BTreeMap::from([("port".to_string(), vec!["adapter".to_string()])]);
    let none = BTreeMap::new();
    let groups = |map: &ProjectMap| {
        let view = view(map);
        [
            view.groups.current,
            view.groups.planned,
            view.groups.changes,
        ]
    };
    // An update turns "implements" into direct use: only Current groups them.
    let update = Status::ProposedUpdate {
        proposed: Review::Judged {
            judgment: RouteDescription {
                role: UseRole::DirectUse,
                other_roles: vec![],
            },
            reason: "No longer implements it.".into(),
            primary: CitationId("fact".into()),
            supporting: vec![],
        },
    };
    assert_eq!(
        groups(&port_and_adapter(UseRole::Implements, update)),
        [grouped.clone(), none.clone(), none.clone()]
    );
    // A removal: Planned leaves the dependency out; Changes still draws it.
    assert_eq!(
        groups(&port_and_adapter(
            UseRole::Implements,
            Status::ProposedRemoval
        )),
        [grouped.clone(), none.clone(), grouped.clone()]
    );
    // An addition: Current leaves it out.
    assert_eq!(
        groups(&port_and_adapter(
            UseRole::Implements,
            Status::ProposedAddition
        )),
        [none, grouped.clone(), grouped]
    );
}

/// A route from an item in `origin` with one hop into each listed module,
/// each receiver using its sender.
fn route_from(origin: &str, modules: &[&str]) -> MapRoute {
    let mut route = route_through(modules, Review::Unreviewed);
    route.origin = RoutePoint::Project(ProjectPoint {
        module: ModuleId(origin.into()),
        item: Some("Thing".into()),
    });
    for hop in &mut route.hops {
        if let HopTarget::Project { link, .. } = &mut hop.to {
            *link = HopLink::ReceiverUsesSender;
        }
    }
    route
}

#[test]
fn an_arrow_lists_the_one_hop_routes_that_travel_along_it() {
    let mut map = mixed_map();
    map.routes = BTreeMap::from([
        // `new` uses `core`: the arrow new → core.
        (RouteId("direct-1".into()), route_from("core", &["new"])),
        (RouteId("direct-2".into()), route_from("core", &["new"])),
        // Two hops: listed among the routes, not under the arrow.
        (
            RouteId("longer".into()),
            route_from("core", &["new", "stray"]),
        ),
        // One hop along a dependency the map does not have.
        (RouteId("orphan".into()), route_from("stray", &["core"])),
    ]);
    let view = view(&map);
    let edge = view
        .edges
        .iter()
        .find(|e| e.from == "new" && e.to == "core")
        .unwrap();
    assert_eq!(edge.routes, ["direct-1", "direct-2"]);
    assert!(
        view.edges
            .iter()
            .filter(|e| !(e.from == "new" && e.to == "core"))
            .all(|e| e.routes.is_empty())
    );
    assert_eq!(view.routes.len(), 4, "every route stays in the view");
}

#[test]
fn route_counts_separate_set_aside_from_unreviewed_in_each_view() {
    let mut map = mixed_map();
    map.routes = BTreeMap::from([
        (
            RouteId("set-aside".into()),
            route_through(
                &["b"],
                Review::Deferred {
                    reason: "Routine.".into(),
                },
            ),
        ),
        (
            RouteId("unreviewed".into()),
            route_through(&["b"], Review::Unreviewed),
        ),
        (
            RouteId("judged".into()),
            route_through(&["b"], judged_route(UseRole::DirectUse)),
        ),
    ]);
    map.routes
        .get_mut(&RouteId("unreviewed".into()))
        .unwrap()
        .status = Status::ProposedUpdate {
        proposed: Review::Deferred {
            reason: "Routine too.".into(),
        },
    };
    let data = serde_json::to_value(view(&map)).unwrap();
    assert_eq!(
        data["route_counts"]["current"],
        serde_json::json!({"judged":1,"set_aside":1,"unreviewed":1})
    );
    for show in ["planned", "changes"] {
        assert_eq!(
            data["route_counts"][show],
            serde_json::json!({"judged":1,"set_aside":2,"unreviewed":0})
        );
    }
    let updated = data["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "unreviewed")
        .unwrap();
    assert_eq!(updated["update"]["review"]["status"], "set_aside");
    assert_eq!(updated["update"]["review"]["reason"], "Routine too.");
    map.routes
        .get_mut(&RouteId("set-aside".into()))
        .unwrap()
        .status = Status::ProposedRemoval;
    map.routes
        .get_mut(&RouteId("judged".into()))
        .unwrap()
        .status = Status::ProposedAddition;
    let counts = view(&map).route_counts;
    assert_eq!(
        (
            counts.current.judged,
            counts.current.set_aside,
            counts.current.unreviewed
        ),
        (0, 1, 1)
    );
    assert_eq!(
        (
            counts.planned.judged,
            counts.planned.set_aside,
            counts.planned.unreviewed
        ),
        (1, 1, 0)
    );
    assert_eq!(
        (
            counts.changes.judged,
            counts.changes.set_aside,
            counts.changes.unreviewed
        ),
        (1, 2, 0)
    );
}

/// `mixed_map` with the `stray` -> `core` dependency judged with these roles.
fn stray_to_core_judged(role: UseRole, other_roles: Vec<UseRole>) -> ProjectMap {
    let mut map = mixed_map();
    let stray = DependencyId {
        from: ModuleId("stray".into()),
        to: ModuleId("core".into()),
    };
    map.dependencies.get_mut(&stray).unwrap().description = Review::Judged {
        judgment: RouteDescription { role, other_roles },
        reason: "Because.".into(),
        primary: CitationId("fact".into()),
        supporting: vec![],
    };
    map
}

fn arrow(roles: &[&str], tail: &str, head: &str) -> Arrow {
    Arrow {
        roles: roles.iter().map(|r| r.to_string()).collect(),
        tail: tail.into(),
        head: head.into(),
    }
}

#[test]
fn a_pair_with_full_injection_and_direct_use_has_two_arrows() {
    let map = stray_to_core_judged(UseRole::FullInjection, vec![UseRole::DirectUse]);
    let view = view(&map);
    let edge = view.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(edge.roles, ["injects", "uses"]);
    assert_eq!(
        edge.arrows,
        [
            arrow(&["uses"], "core", "stray"),
            arrow(&["injects"], "stray", "core"),
        ]
    );
}

#[test]
fn use_roles_share_an_arrow_and_each_moving_role_has_its_own() {
    let map = stray_to_core_judged(
        UseRole::Wires,
        vec![
            UseRole::Incidental,
            UseRole::AdaptedInjection,
            UseRole::Implements,
            UseRole::SuppliesInput,
        ],
    );
    let view = view(&map);
    let edge = view.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(
        edge.arrows,
        [
            arrow(&["incidental", "implements"], "core", "stray"),
            arrow(&["wires"], "core", "stray"),
            arrow(&["adapts"], "stray", "core"),
            arrow(&["supplies"], "stray", "core"),
        ]
    );
}

#[test]
fn an_unreviewed_dependency_has_one_arrow_to_its_user() {
    let view = view(&mixed_map());
    let edge = view.edges.iter().find(|e| e.from == "new").unwrap();
    assert_eq!(edge.arrows, [arrow(&["unreviewed"], "core", "new")]);
}

#[test]
fn an_update_draws_the_arrows_of_its_new_roles() {
    let mut map = mixed_map();
    let stray = DependencyId {
        from: ModuleId("stray".into()),
        to: ModuleId("core".into()),
    };
    map.dependencies.get_mut(&stray).unwrap().status = Status::ProposedUpdate {
        proposed: Review::Judged {
            judgment: RouteDescription {
                role: UseRole::DirectUse,
                other_roles: vec![UseRole::FullInjection],
            },
            reason: "Uses it and passes it on.".into(),
            primary: CitationId("fact".into()),
            supporting: vec![],
        },
    };
    let view = view(&map);
    let edge = view.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(edge.arrows, [arrow(&["uses", "other"], "core", "stray")]);
    let update = edge.update.as_ref().expect("an update");
    assert_eq!(
        update.arrows,
        [
            arrow(&["uses"], "core", "stray"),
            arrow(&["injects"], "stray", "core"),
        ]
    );
}

#[test]
fn an_implementation_s_arrows_follow_it_from_implementer_to_each_receiver() {
    // keymode implements; program wires it from keymode, then injects it in
    // full into server, which injects it in full into mcp.
    let wires = arrows("program", "keymode", &["wires".into()]);
    let first = arrows("program", "server", &["injects".into()]);
    let second = arrows("server", "mcp", &["injects".into()]);
    assert_eq!(wires, [arrow(&["wires"], "keymode", "program")]);
    assert_eq!(first, [arrow(&["injects"], "program", "server")]);
    assert_eq!(second, [arrow(&["injects"], "server", "mcp")]);
}

#[test]
fn each_hop_tells_the_page_how_it_joins_its_modules() {
    // The page decides each traced step's role from the hop's link, as
    // map-builder does.
    let mut route = route_through(&["p", "q", "q"], judged_route(UseRole::FullInjection));
    if let HopTarget::Project { link, .. } = &mut route.hops[2].to {
        *link = HopLink::SameModule;
    }
    route.hops.push(MapHop {
        to: HopTarget::Outside(OutsidePoint::External("tokio".into())),
        evidence: vec![CitationId("fact".into())],
        support: HopSupport::Established,
        role: None,
    });
    let mut map = mixed_map();
    map.routes = BTreeMap::from([(RouteId("r".into()), route)]);
    let view = view(&map);
    let links: Vec<Option<&str>> = view.routes[0].hops.iter().map(|hop| hop.link).collect();
    assert_eq!(
        links,
        [
            Some("receiver_uses_sender"),
            Some("sender_uses_receiver"),
            Some("same_module"),
            None
        ]
    );
}

#[test]
fn a_dependency_set_aside_shows_as_set_aside_not_awaiting_review() {
    // map-builder defers a dependency only when every route along it was
    // set aside, so the page shows it as the routes are shown.
    let mut map = mixed_map();
    let id = DependencyId {
        from: ModuleId("new".into()),
        to: ModuleId("core".into()),
    };
    map.dependencies.get_mut(&id).unwrap().description = Review::Deferred {
        reason: "Declared dependency only.".into(),
    };
    let view = view(&map);
    let edge = view
        .edges
        .iter()
        .find(|e| e.from == "new" && e.to == "core")
        .unwrap();
    assert_eq!(edge.review.status, "set_aside");
    assert_eq!(
        edge.review.reason.as_deref(),
        Some("Declared dependency only.")
    );
}

#[test]
fn routes_with_the_same_review_share_one_stored_copy() {
    // A relationship citing many routes gives each the same reason and
    // citations; the page data stores that review once.
    let mut map = mixed_map();
    map.routes = BTreeMap::from([
        (
            RouteId("a".into()),
            route_through(&["p"], judged_route(UseRole::FullInjection)),
        ),
        (
            RouteId("b".into()),
            route_through(&["q"], judged_route(UseRole::FullInjection)),
        ),
        (
            RouteId("c".into()),
            route_through(&["p"], Review::Unreviewed),
        ),
    ]);
    let view = view(&map);
    let reviews: Vec<usize> = view.routes.iter().map(|route| route.review).collect();
    assert_eq!(reviews, [0, 0, 1]);
    assert_eq!(view.route_reviews.len(), 2);
    assert_eq!(view.route_reviews[0].status, "judged");
    assert_eq!(view.route_reviews[1].status, "unreviewed");
    assert_eq!(view.route_counts.current.judged, 2);
    assert_eq!(view.route_counts.current.unreviewed, 1);
}

#[test]
fn wires_arrow_follows_the_direction_of_handing_from_hop_links() {
    // `stray` builds its own implementation and hands it to `core` it calls
    // (dependency stray -> core, hop link SenderUsesReceiver): wires arrow
    // must run stray -> core, while direct-use still runs core -> stray.
    let mut map = stray_to_core_judged(UseRole::DirectUse, vec![UseRole::Wires]);
    let fact = CitationId("fact".into());
    map.routes = BTreeMap::from([(
        RouteId("r-self".into()),
        MapRoute {
            status: Status::Observed,
            use_sites: vec![fact.clone()],
            origin: RoutePoint::Project(ProjectPoint {
                module: ModuleId("stray".into()),
                item: Some("FakeCore".into()),
            }),
            hops: vec![
                MapHop {
                    to: HopTarget::Project {
                        point: ProjectPoint {
                            module: ModuleId("stray".into()),
                            item: None,
                        },
                        link: HopLink::SameModule,
                    },
                    evidence: vec![fact.clone()],
                    support: HopSupport::Established,
                    role: None,
                },
                MapHop {
                    to: HopTarget::Project {
                        point: ProjectPoint {
                            module: ModuleId("core".into()),
                            item: None,
                        },
                        link: HopLink::SenderUsesReceiver,
                    },
                    evidence: vec![fact.clone()],
                    support: HopSupport::Established,
                    role: Some(UseRole::Wires),
                },
            ],
            end: MapRouteEnd::ReachedUse,
            description: judged_route(UseRole::Wires),
        },
    )]);
    let v = view(&map);
    let edge = v.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(
        edge.arrows,
        [
            arrow(&["uses"], "core", "stray"),
            arrow(&["wires"], "stray", "core"),
        ]
    );

    // If another route on the same dependency wires in the opposite direction
    // (core -> stray via ReceiverUsesSender), both wires arrows are drawn.
    map.routes.insert(
        RouteId("r-pull".into()),
        MapRoute {
            status: Status::Observed,
            use_sites: vec![fact.clone()],
            origin: RoutePoint::Project(ProjectPoint {
                module: ModuleId("core".into()),
                item: Some("RealCore".into()),
            }),
            hops: vec![MapHop {
                to: HopTarget::Project {
                    point: ProjectPoint {
                        module: ModuleId("stray".into()),
                        item: None,
                    },
                    link: HopLink::ReceiverUsesSender,
                },
                evidence: vec![fact],
                support: HopSupport::Established,
                role: Some(UseRole::Wires),
            }],
            end: MapRouteEnd::ReachedUse,
            description: judged_route(UseRole::Wires),
        },
    );
    let both = view(&map);
    let edge = both.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(
        edge.arrows,
        [
            arrow(&["uses"], "core", "stray"),
            arrow(&["wires"], "core", "stray"),
            arrow(&["wires"], "stray", "core"),
        ]
    );
}

#[test]
fn an_unreviewed_route_with_an_explicit_forward_wires_hop_still_directs_the_wires_arrow() {
    let mut map = stray_to_core_judged(UseRole::Wires, vec![]);
    let fact = CitationId("fact".into());
    map.routes = BTreeMap::from([(
        RouteId("r-unreviewed".into()),
        MapRoute {
            status: Status::Observed,
            use_sites: vec![fact.clone()],
            origin: RoutePoint::Project(ProjectPoint {
                module: ModuleId("stray".into()),
                item: Some("FakeCore".into()),
            }),
            hops: vec![MapHop {
                to: HopTarget::Project {
                    point: ProjectPoint {
                        module: ModuleId("core".into()),
                        item: None,
                    },
                    link: HopLink::SenderUsesReceiver,
                },
                evidence: vec![fact],
                support: HopSupport::Established,
                role: Some(UseRole::Wires),
            }],
            end: MapRouteEnd::ReachedUse,
            description: Review::Unreviewed,
        },
    )]);
    let v = view(&map);
    let edge = v.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(edge.arrows, [arrow(&["wires"], "stray", "core")]);
    assert_eq!(edge.arrows_by_view, None);
}

#[test]
fn route_proposals_update_an_observed_dependency_s_wires_arrow_direction_per_view() {
    let fact = CitationId("fact".into());
    let forward_route = |status: Status<RouteDescription>, support: HopSupport| MapRoute {
        status,
        use_sites: vec![fact.clone()],
        origin: RoutePoint::Project(ProjectPoint {
            module: ModuleId("stray".into()),
            item: Some("FakeCore".into()),
        }),
        hops: vec![MapHop {
            to: HopTarget::Project {
                point: ProjectPoint {
                    module: ModuleId("core".into()),
                    item: None,
                },
                link: HopLink::SenderUsesReceiver,
            },
            evidence: vec![fact.clone()],
            support,
            role: Some(UseRole::Wires),
        }],
        end: MapRouteEnd::ReachedUse,
        description: judged_route(UseRole::Wires),
    };

    let valid_map = || {
        let mut map = stray_to_core_judged(UseRole::Wires, vec![]);
        map.layers = Layers::new(vec![
            LayerName("Elsewhere".into()),
            LayerName("Core".into()),
        ])
        .unwrap();
        map
    };

    // Case 1: Observed dependency judged Wires, with a ProposedAddition forward
    // wiring route. Current keeps default core -> stray; Planned and Changes
    // draw stray -> core so the proposed forward handoff can be traced.
    let mut added = valid_map();
    added.routes = BTreeMap::from([(
        RouteId("r-added".into()),
        forward_route(Status::ProposedAddition, HopSupport::Proposed),
    )]);
    assert!(added.problems().is_empty(), "{:?}", added.problems());
    let v = view(&added);
    let edge = v.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(edge.arrows, [arrow(&["wires"], "core", "stray")]);
    assert_eq!(
        edge.arrows_by_view,
        Some(ArrowsByView {
            current: vec![arrow(&["wires"], "core", "stray")],
            planned: vec![arrow(&["wires"], "stray", "core")],
            changes: vec![arrow(&["wires"], "stray", "core")],
        })
    );

    // Case 2: Observed dependency judged Wires, with a ProposedRemoval forward
    // wiring route. Current and Changes draw stray -> core; Planned falls back
    // to core -> stray once the route is removed.
    let mut removed = valid_map();
    removed.routes = BTreeMap::from([(
        RouteId("r-removed".into()),
        forward_route(Status::ProposedRemoval, HopSupport::Established),
    )]);
    assert!(removed.problems().is_empty(), "{:?}", removed.problems());
    let v = view(&removed);
    let edge = v.edges.iter().find(|e| e.from == "stray").unwrap();
    assert_eq!(edge.arrows, [arrow(&["wires"], "stray", "core")]);
    assert_eq!(
        edge.arrows_by_view,
        Some(ArrowsByView {
            current: vec![arrow(&["wires"], "stray", "core")],
            planned: vec![arrow(&["wires"], "core", "stray")],
            changes: vec![arrow(&["wires"], "stray", "core")],
        })
    );
}

#[test]
fn only_a_hop_into_a_method_s_self_is_a_receiver() {
    let into = |item: &str| HopTarget::Project {
        point: ProjectPoint {
            module: ModuleId("m".into()),
            item: Some(item.into()),
        },
        link: HopLink::SenderUsesReceiver,
    };
    assert!(is_receiver(&into("Entropy::random_chars.self")));
    // The TypeScript grapher names a parameter written `self` in source
    // `self (named)`: a value passed to it is handed over.
    assert!(!is_receiver(&into("reviewSelf.self (named)")));
    assert!(!is_receiver(&into("serve.argument 0")));
}

fn program_test_map(
    target: Option<&str>,
    modules: &[(&str, Status<ModuleDescription>, Option<ModuleKind>)],
    units: &[&str],
) -> ProjectMap {
    let mut evidence = BTreeMap::from([(
        CitationId("note".into()),
        MapEvidence {
            kind: EvidenceKind::Source,
            build_unit: None,
            summary: "Note.".into(),
            location: None,
        },
    )]);
    for (index, unit) in units.iter().enumerate() {
        evidence.insert(
            CitationId(format!("fact:{index}")),
            MapEvidence {
                kind: EvidenceKind::Source,
                build_unit: Some(UnitId((*unit).into())),
                summary: format!("Evidence in {unit}."),
                location: None,
            },
        );
    }
    let map_modules = modules
        .iter()
        .map(|(name, status, kind)| {
            let description = match kind {
                Some(kind) => Review::Judged {
                    judgment: ModuleDescription {
                        concern: format!("{name} concern."),
                        kind: kind.clone(),
                        layer: Some(LayerName("Program".into())),
                    },
                    reason: "Judged.".into(),
                    primary: CitationId("note".into()),
                    supporting: vec![],
                },
                None => Review::Unreviewed,
            };
            (
                ModuleId((*name).into()),
                MapModule {
                    status: status.clone(),
                    name: (*name).into(),
                    repository: None,
                    surface: vec![],
                    description,
                },
            )
        })
        .collect();
    ProjectMap {
        project: "test".into(),
        source: target.map(|target| MapSource {
            graph_id: GraphId("test@1".into()),
            source_revision: SourceRevision("abc".into()),
            target: target.into(),
            configuration: "default features".into(),
        }),
        layers: Layers::new(vec![LayerName("Program".into())]).unwrap(),
        modules: map_modules,
        dependencies: BTreeMap::new(),
        routes: BTreeMap::new(),
        evidence,
        coverage_gaps: vec![],
    }
}

fn program_names(map: &ProjectMap) -> Vec<String> {
    view(map)
        .crates
        .into_iter()
        .filter(|c| c.program)
        .map(|c| c.name)
        .collect()
}

#[test]
fn composition_libraries_are_not_marked_as_programs() {
    // Mirrors kashkeshet: 8 composition modules, only 4 are binary programs;
    // kkt-server and three command-assembly libraries are library crates.
    let map = program_test_map(
        Some("kashkeshet,kkt-cli,kkt-watch,kkt-mcp-stdio"),
        &[
            (
                "kashkeshet",
                Status::Observed,
                Some(ModuleKind::Composition),
            ),
            ("kkt-cli", Status::Observed, Some(ModuleKind::Composition)),
            ("kkt-watch", Status::Observed, Some(ModuleKind::Effect)),
            ("kkt-mcp-stdio", Status::Observed, None),
            (
                "kkt-server",
                Status::Observed,
                Some(ModuleKind::Composition),
            ),
            ("kkt-cmd-a", Status::Observed, Some(ModuleKind::Composition)),
            ("kkt-cmd-b", Status::Observed, Some(ModuleKind::Composition)),
            ("kkt-cmd-c", Status::Observed, Some(ModuleKind::Composition)),
        ],
        &[
            "kashkeshet/bin:kashkeshet",
            "kashkeshet/lib:kashkeshet",
            "kkt-cli/bin:kkt",
            "kkt-watch/bin:kkt_watch",
            "kkt-mcp-stdio/bin:kkt_mcp_stdio",
            "kkt-server/lib:kkt_server",
            "kkt-cmd-a/lib:kkt_cmd_a",
            "kkt-cmd-b/lib:kkt_cmd_b",
            "kkt-cmd-c/lib:kkt_cmd_c",
        ],
    );
    assert_eq!(
        program_names(&map),
        ["kashkeshet", "kkt-cli", "kkt-mcp-stdio", "kkt-watch"]
    );
}

#[test]
fn explicit_target_kinds_and_library_only_builds_are_distinguished() {
    let modules = [
        ("app", Status::Observed, Some(ModuleKind::Composition)),
        ("lib-comp", Status::Observed, Some(ModuleKind::Composition)),
        (
            "proposed",
            Status::ProposedAddition,
            Some(ModuleKind::Composition),
        ),
    ];

    // Explicit `pkg/bin:name` marks only `pkg`.
    let bin_target = program_test_map(Some("app/bin:serve"), &modules, &["app/bin:serve"]);
    assert_eq!(program_names(&bin_target), ["app"]);

    // Explicit `lib`, `example`, `test`, `bench` are never programs, even when
    // rustc emits a `bin:` crate type for an example.
    for (target, units) in [
        ("app/lib:app", vec!["app/lib:app"]),
        ("app/example:demo", vec!["app/bin:demo"]),
        ("app/test:it", vec!["app/bin:it/test"]),
        ("app/bench:perf", vec!["app/bin:perf/test"]),
    ] {
        let map = program_test_map(Some(target), &modules, &units);
        assert!(program_names(&map).is_empty(), "target {target}");
    }

    // A library package mapped directly has only a `lib:` unit: not a program.
    let lib_only = program_test_map(Some("lib-comp"), &modules, &["lib-comp/lib:lib_comp"]);
    assert!(program_names(&lib_only).is_empty());

    // A test unit alone does not mark a package as a program.
    let test_only = program_test_map(Some("app"), &modules, &["app/bin:app/test"]);
    assert!(program_names(&test_only).is_empty());

    // A bare target with no recorded build-unit evidence is treated as
    // unknown rather than inferred to be a binary.
    let no_units = program_test_map(Some("app,proposed"), &modules, &[]);
    assert!(program_names(&no_units).is_empty());

    // TypeScript maps (`tsconfig.json`) and standalone drafts (`source: None`)
    // do not tag composition modules as programs.
    let ts_modules = [
        (
            "@sample/app",
            Status::Observed,
            Some(ModuleKind::Composition),
        ),
        (
            "@sample/server",
            Status::Observed,
            Some(ModuleKind::Composition),
        ),
    ];
    let ts = program_test_map(
        Some("tsconfig.json"),
        &ts_modules,
        &["@sample/app:tsconfig.json", "@sample/server:tsconfig.json"],
    );
    assert!(program_names(&ts).is_empty());

    let draft = program_test_map(None, &modules, &[]);
    assert!(program_names(&draft).is_empty());
}

#[test]
fn repositories_are_empty_for_single_repo_maps_and_listed_when_other_repos_exist() {
    let base = sharsheret();
    let single = view(&base);
    assert!(single.repositories.is_empty());
    assert!(single.crates.iter().all(|c| c.repository.is_none()));

    let mut multi = base;
    let first = multi.modules.keys().next().unwrap().clone();
    let second = multi.modules.keys().nth(1).unwrap().clone();
    let third = multi.modules.keys().nth(2).unwrap().clone();
    multi.modules.get_mut(&first).unwrap().repository = Some("kkt-pro".into());
    multi.modules.get_mut(&second).unwrap().repository = Some("aux-tools".into());
    // Naming the map's own project explicitly normalizes to `None`.
    let own_project = multi.project.clone();
    multi.modules.get_mut(&third).unwrap().repository = Some(own_project.clone());

    let shown = view(&multi);
    assert_eq!(
        shown.repositories,
        [own_project, "aux-tools".into(), "kkt-pro".into()]
    );
    let by_name: BTreeMap<&str, Option<&str>> = shown
        .crates
        .iter()
        .map(|c| (c.name.as_str(), c.repository.as_deref()))
        .collect();
    assert_eq!(by_name[first.0.as_str()], Some("kkt-pro"));
    assert_eq!(by_name[second.0.as_str()], Some("aux-tools"));
    assert_eq!(by_name[third.0.as_str()], None);
}
