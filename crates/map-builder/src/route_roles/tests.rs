use super::*;
use project_map::{
    CitationId, HopSupport, MapHop, MapRouteEnd, ModuleId, ProjectPoint, RoutePoint, Status,
};

fn cite(key: &str) -> CitationId {
    CitationId(key.into())
}

fn dependency(from: &str, to: &str) -> DependencyId {
    DependencyId {
        from: ModuleId(from.into()),
        to: ModuleId(to.into()),
    }
}

fn hop(module: &str, link: HopLink, role: Option<UseRole>) -> MapHop {
    MapHop {
        to: HopTarget::Project {
            point: ProjectPoint {
                module: ModuleId(module.into()),
                item: None,
            },
            link,
        },
        evidence: vec![cite("fact:hop")],
        support: HopSupport::Established,
        role,
    }
}

fn judged(role: UseRole) -> Review<RouteDescription> {
    Review::Judged {
        judgment: RouteDescription {
            role,
            other_roles: vec![],
        },
        reason: "Carried on.".into(),
        primary: cite("route:r"),
        supporting: vec![],
    }
}

/// keymode's implementation, wired into program, then injected into server
/// and from there into mcp. No hop has a role of its own.
fn injection_route(description: Review<RouteDescription>) -> BTreeMap<RouteId, MapRoute> {
    BTreeMap::from([(
        RouteId("r".into()),
        MapRoute {
            status: Status::Observed,
            use_sites: vec![],
            origin: RoutePoint::Project(ProjectPoint {
                module: ModuleId("keymode".into()),
                item: Some("KeyMode".into()),
            }),
            hops: vec![
                hop("program", HopLink::ReceiverUsesSender, None),
                hop("server", HopLink::SenderUsesReceiver, None),
                hop("server", HopLink::SameModule, None),
                hop("mcp", HopLink::SenderUsesReceiver, None),
            ],
            end: MapRouteEnd::ReachedUse,
            description,
        },
    )])
}

fn roles(steps: &BTreeMap<DependencyId, Vec<Step>>) -> Vec<(DependencyId, UseRole)> {
    steps
        .iter()
        .flat_map(|(id, steps)| steps.iter().map(move |s| (id.clone(), s.role.clone())))
        .collect()
}

#[test]
fn a_route_judged_full_injection_gives_each_step_its_role() {
    let steps = steps(&injection_route(judged(UseRole::FullInjection)));
    assert_eq!(
        roles(&steps),
        [
            (dependency("program", "keymode"), UseRole::Wires),
            (dependency("program", "server"), UseRole::FullInjection),
            (dependency("server", "mcp"), UseRole::FullInjection),
        ]
    );
    assert_eq!(
        steps[&dependency("server", "mcp")][0].route,
        RouteId("r".into())
    );
}

#[test]
fn a_hop_s_own_moving_role_wins_over_the_route_s() {
    let mut routes = injection_route(judged(UseRole::FullInjection));
    let route = routes.values_mut().next().unwrap();
    route.hops[3].role = Some(UseRole::AdaptedInjection);
    // A hop role that moves nothing leaves the route's role in charge.
    route.hops[1].role = Some(UseRole::DirectUse);
    let steps = steps(&routes);
    assert_eq!(
        roles(&steps),
        [
            (dependency("program", "keymode"), UseRole::Wires),
            (dependency("program", "server"), UseRole::FullInjection),
            (dependency("server", "mcp"), UseRole::AdaptedInjection),
        ]
    );
}

#[test]
fn routes_without_a_moving_role_or_judgment_give_nothing() {
    assert!(steps(&injection_route(judged(UseRole::DirectUse))).is_empty());
    assert!(steps(&injection_route(Review::Unreviewed)).is_empty());
    assert!(
        steps(&injection_route(Review::Deferred {
            reason: "Routine.".into()
        }))
        .is_empty()
    );
}

#[test]
fn supplied_input_marks_only_the_steps_that_pass_a_value_on() {
    let steps = steps(&injection_route(judged(UseRole::SuppliesInput)));
    assert_eq!(
        roles(&steps),
        [
            (dependency("program", "server"), UseRole::SuppliesInput),
            (dependency("server", "mcp"), UseRole::SuppliesInput),
        ]
    );
}

fn step(role: UseRole, route: &str) -> Step {
    Step {
        role,
        route: RouteId(route.into()),
    }
}

#[test]
fn an_unreviewed_dependency_is_judged_by_its_steps() {
    let review = with_steps(
        Review::Unreviewed,
        &[
            step(UseRole::FullInjection, "a"),
            step(UseRole::FullInjection, "b"),
            step(UseRole::FullInjection, "c"),
        ],
    );
    assert_eq!(
        review,
        Review::Judged {
            judgment: RouteDescription {
                role: UseRole::FullInjection,
                other_roles: vec![],
            },
            reason: "Takes the role full injection from judged routes a, b and c, \
                     which travel along this dependency."
                .into(),
            primary: cite("route:a"),
            supporting: vec![cite("route:b"), cite("route:c")],
        }
    );
}

#[test]
fn a_judged_dependency_keeps_its_role_and_gains_the_missing_ones() {
    let review = with_steps(
        Review::Judged {
            judgment: RouteDescription {
                role: UseRole::DirectUse,
                other_roles: vec![],
            },
            reason: "Uses it.".into(),
            primary: cite("fact:use"),
            supporting: vec![],
        },
        &[step(UseRole::FullInjection, "a")],
    );
    assert_eq!(
        review,
        Review::Judged {
            judgment: RouteDescription {
                role: UseRole::DirectUse,
                other_roles: vec![UseRole::FullInjection],
            },
            reason: "Uses it.\nTakes the role full injection from judged route a, \
                     which travels along this dependency."
                .into(),
            primary: cite("fact:use"),
            supporting: vec![cite("route:a")],
        }
    );
}

#[test]
fn the_reason_names_each_role_s_routes_and_copies_nothing_the_evaluator_wrote_about_the_route() {
    // The route's reason is about the whole route; a dependency it only
    // passes through gets a sentence of its own for each role instead.
    let mut routes = injection_route(Review::Judged {
        judgment: RouteDescription {
            role: UseRole::FullInjection,
            other_roles: vec![UseRole::Other("injected-by-program".into())],
        },
        reason: "server hands the rules to mcp unchanged.".into(),
        primary: cite("route:r"),
        supporting: vec![],
    });
    let route = routes.values().next().unwrap().clone();
    routes.insert(RouteId("wiring".into()), route);
    let steps = steps(&routes);
    let review = with_steps(Review::Unreviewed, &steps[&dependency("program", "server")]);
    let Review::Judged {
        judgment, reason, ..
    } = review
    else {
        panic!("not judged: {review:?}");
    };
    assert_eq!(judgment.role, UseRole::FullInjection);
    assert_eq!(judgment.other_roles, vec![]);
    assert_eq!(
        reason,
        "Takes the role full injection from judged routes r and wiring, \
         which travel along this dependency."
    );
    // A dependency with steps of two roles has a sentence for each.
    let review = with_steps(
        Review::Unreviewed,
        &[
            step(UseRole::Wires, "a"),
            step(UseRole::FullInjection, "b"),
            step(UseRole::Wires, "a"),
        ],
    );
    let Review::Judged { reason, .. } = review else {
        panic!("not judged: {review:?}");
    };
    assert_eq!(
        reason,
        "Takes the role wires from judged route a, which travels along this dependency.\n\
         Takes the role full injection from judged route b, which travels along this dependency."
    );
}

#[test]
fn no_steps_leave_the_review_as_it_was() {
    assert_eq!(with_steps(Review::Unreviewed, &[]), Review::Unreviewed);
}

#[test]
fn a_route_starting_at_the_implementer_wires_its_first_step_even_when_sender_calls_receiver() {
    // program builds its own FakeStore and passes it to server, which passes
    // it unchanged to mcp.
    let self_constructed = |role: UseRole| {
        BTreeMap::from([(
            RouteId("r".into()),
            MapRoute {
                status: Status::Observed,
                use_sites: vec![],
                origin: RoutePoint::Project(ProjectPoint {
                    module: ModuleId("program".into()),
                    item: Some("FakeStore".into()),
                }),
                hops: vec![
                    hop("program", HopLink::SameModule, None),
                    hop("server", HopLink::SenderUsesReceiver, None),
                    hop("mcp", HopLink::SenderUsesReceiver, None),
                ],
                end: MapRouteEnd::ReachedUse,
                description: judged(role),
            },
        )])
    };

    // Judged full-injection: first cross-module step is wires, later step is full-injection.
    let full = steps(&self_constructed(UseRole::FullInjection));
    assert_eq!(
        roles(&full),
        [
            (dependency("program", "server"), UseRole::Wires),
            (dependency("server", "mcp"), UseRole::FullInjection),
        ]
    );

    // Judged wires alone: only the first cross-module step is wires.
    let wired = steps(&self_constructed(UseRole::Wires));
    assert_eq!(
        roles(&wired),
        [(dependency("program", "server"), UseRole::Wires)]
    );

    // Judged adapted-injection with no hop marked: no step is guessed to
    // be the adapting one, so the steps are wires, then full injection.
    let adapted = steps(&self_constructed(UseRole::AdaptedInjection));
    assert_eq!(
        roles(&adapted),
        [
            (dependency("program", "server"), UseRole::Wires),
            (dependency("server", "mcp"), UseRole::FullInjection),
        ]
    );
}

#[test]
fn only_the_hop_marked_adapted_is_the_adapting_step() {
    // keymode's implementation is wired into program, passed unchanged to
    // server, and adapted on the way into mcp. The route is judged adapted
    // injection, and the evaluator marks the adapting hop.
    let mut routes = injection_route(judged(UseRole::AdaptedInjection));
    let route = routes.values_mut().next().unwrap();
    route.hops[3].role = Some(UseRole::AdaptedInjection);
    assert_eq!(
        roles(&steps(&routes)),
        [
            (dependency("program", "keymode"), UseRole::Wires),
            (dependency("program", "server"), UseRole::FullInjection),
            (dependency("server", "mcp"), UseRole::AdaptedInjection),
        ]
    );
}

#[test]
fn an_adapted_injection_with_no_marked_hop_passes_the_value_on_in_full() {
    assert_eq!(
        roles(&steps(&injection_route(judged(UseRole::AdaptedInjection)))),
        [
            (dependency("program", "keymode"), UseRole::Wires),
            (dependency("program", "server"), UseRole::FullInjection),
            (dependency("server", "mcp"), UseRole::FullInjection),
        ]
    );
}

#[test]
fn a_step_into_a_method_s_receiver_is_a_call_on_the_value_and_takes_no_role() {
    // server calls a method of mcp's on the value it holds: the hop lands
    // on the method's `self`. That is use, not a hand-off, even with a
    // moving role of its own.
    let mut routes = injection_route(judged(UseRole::FullInjection));
    let route = routes.values_mut().next().unwrap();
    let HopTarget::Project { point, .. } = &mut route.hops[3].to else {
        unreachable!("the fixture's hops are in the project");
    };
    point.item = Some("Mcp::serve.self".into());
    route.hops[3].role = Some(UseRole::FullInjection);
    assert_eq!(
        roles(&steps(&routes)),
        [
            (dependency("program", "keymode"), UseRole::Wires),
            (dependency("program", "server"), UseRole::FullInjection),
        ]
    );
}

#[test]
fn a_step_into_an_argument_named_self_in_source_is_a_hand_off() {
    // The TypeScript grapher names a parameter written `self` in source
    // `self (named)`, so a value passed to it is handed over.
    let mut routes = injection_route(judged(UseRole::FullInjection));
    let route = routes.values_mut().next().unwrap();
    let HopTarget::Project { point, .. } = &mut route.hops[3].to else {
        unreachable!("the fixture's hops are in the project");
    };
    point.item = Some("serve.self (named)".into());
    assert_eq!(
        roles(&steps(&routes)),
        [
            (dependency("program", "keymode"), UseRole::Wires),
            (dependency("program", "server"), UseRole::FullInjection),
            (dependency("server", "mcp"), UseRole::FullInjection),
        ]
    );
}
