use super::*;
use project_map::{HopSupport, MapHop, MapRouteEnd, ModuleId, ProjectPoint, RoutePoint, Status};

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
        cite("route:r")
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

fn step(role: UseRole, route: &str, reason: &str) -> Step {
    Step {
        role,
        route: cite(route),
        reason: reason.into(),
    }
}

#[test]
fn an_unreviewed_dependency_is_judged_by_its_steps() {
    let review = with_steps(
        Review::Unreviewed,
        &[
            step(UseRole::FullInjection, "route:a", "Passed on."),
            step(UseRole::FullInjection, "route:b", "Passed on too."),
        ],
    );
    assert_eq!(
        review,
        Review::Judged {
            judgment: RouteDescription {
                role: UseRole::FullInjection,
                other_roles: vec![],
            },
            reason: "Passed on.\nPassed on too.".into(),
            primary: cite("route:a"),
            supporting: vec![cite("route:b")],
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
        &[step(UseRole::FullInjection, "route:a", "Passed on.")],
    );
    assert_eq!(
        review,
        Review::Judged {
            judgment: RouteDescription {
                role: UseRole::DirectUse,
                other_roles: vec![UseRole::FullInjection],
            },
            reason: "Uses it.\nPassed on.".into(),
            primary: cite("fact:use"),
            supporting: vec![cite("route:a")],
        }
    );
}

#[test]
fn no_steps_leave_the_review_as_it_was() {
    assert_eq!(with_steps(Review::Unreviewed, &[]), Review::Unreviewed);
}
