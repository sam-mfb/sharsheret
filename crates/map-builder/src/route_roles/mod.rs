//! The roles a dependency takes from the judged routes that travel along it.
//!
//! An evaluator can judge an injection on a route alone, without citing the
//! facts of each dependency the route crosses. The map still draws each step
//! of that route as an arrow, so each dependency a step travels along takes
//! the step's role:
//!
//! - A hop that has a role of its own that moves something (wires,
//!   full-injection, adapted-injection or supplies-input) gives that role.
//! - Otherwise the route's own first such role decides, by the way the hop
//!   joins its two modules. For a route judged wires or an injection, the
//!   first step out of the implementer's module is wires, whichever side
//!   makes the call (receiver uses sender or sender uses receiver). Later
//!   steps where the sender uses the receiver pass the value on: full
//!   injection, or supplied input for a route judged supplies input. Any
//!   other step takes no role.
//! - A step into a method's receiver (a place labelled `.self`) is a call
//!   the receiving module's code makes on the value, such as a contract's
//!   provided method: use, not a hand-off. It takes no moving role, whatever
//!   the route's, though it is still a step.
//! - Only one step of an adapted injection adapts the value: the hop the
//!   evaluator marks adapted-injection by citing its facts. The route's
//!   other steps pass the value on unchanged, so they take the roles above
//!   as for a full injection. When no hop is marked, no step is guessed to
//!   be the adapting one; the evaluator's check warns instead.
//!
//! A dependency without a judgment becomes judged by these steps, resting on
//! the routes they come from. A judged dependency keeps its role and gains
//! the missing roles as other roles and the routes as supporting citations.
//! Either way the reason gains one sentence for each role the steps give,
//! naming the routes it comes from, unless the review already cites the
//! route with that role. The routes' own reasons are not copied:
//! the evaluator wrote them about the whole route, often about other
//! dependencies along it.

use crate::citations::route_citation;
use crate::points::is_receiver;
use project_map::{
    DependencyId, HopLink, HopTarget, MapRoute, Review, RouteDescription, RouteId, UseRole,
};
use std::collections::BTreeMap;

/// A role one judged route gives a dependency it travels along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub role: UseRole,
    pub route: RouteId,
}

/// The roles each dependency takes from the judged routes along it, in
/// route order.
pub(crate) fn steps(routes: &BTreeMap<RouteId, MapRoute>) -> BTreeMap<DependencyId, Vec<Step>> {
    let mut found: BTreeMap<DependencyId, Vec<Step>> = BTreeMap::new();
    for (id, route) in routes {
        let Review::Judged { judgment, .. } = &route.description else {
            continue;
        };
        let route_role = std::iter::once(&judgment.role)
            .chain(&judgment.other_roles)
            .find(|role| moves(role));
        let mut first = true;
        for (index, hop) in route.hops.iter().enumerate() {
            let Some(dependency) = route.hop_dependency(index) else {
                continue;
            };
            let HopTarget::Project { point, link } = &hop.to else {
                continue;
            };
            let role = match (&hop.role, route_role) {
                _ if is_receiver(point) => None,
                (Some(own), _) if moves(own) => Some(own.clone()),
                (_, Some(route_role)) => step_role(route_role, link, first),
                _ => None,
            };
            first = false;
            if let Some(role) = role {
                found.entry(dependency).or_default().push(Step {
                    role,
                    route: id.clone(),
                });
            }
        }
    }
    found
}

/// The role of a step of a route judged `route_role`, whose hop has no
/// moving role of its own, from how the step's hop joins its modules and
/// whether it is the route's first step. Such a step of an adapted
/// injection does not adapt the value, so it is wires or full injection.
fn step_role(route_role: &UseRole, link: &HopLink, first: bool) -> Option<UseRole> {
    match (route_role, link) {
        (
            UseRole::Wires | UseRole::FullInjection | UseRole::AdaptedInjection,
            HopLink::ReceiverUsesSender | HopLink::SenderUsesReceiver,
        ) if first => Some(UseRole::Wires),
        (UseRole::FullInjection | UseRole::AdaptedInjection, HopLink::SenderUsesReceiver) => {
            Some(UseRole::FullInjection)
        }
        (UseRole::SuppliesInput, HopLink::SenderUsesReceiver) => Some(UseRole::SuppliesInput),
        _ => None,
    }
}

/// Whether in this role an implementation or value moves from one module to
/// another.
pub(crate) fn moves(role: &UseRole) -> bool {
    matches!(
        role,
        UseRole::Wires
            | UseRole::FullInjection
            | UseRole::AdaptedInjection
            | UseRole::SuppliesInput
    )
}

/// `review` with the roles and routes of `steps` added, and a sentence
/// for each role naming the routes that give it.
pub(crate) fn with_steps(
    review: Review<RouteDescription>,
    steps: &[Step],
) -> Review<RouteDescription> {
    let Some(first) = steps.first() else {
        return review;
    };
    let citation = |step: &Step| route_citation(&project_graph::RouteId(step.route.0.clone()));
    // What the dependency's own review already says: a step it already
    // cites with the same role adds no sentence.
    let held = |step: &Step| match &review {
        Review::Judged {
            judgment,
            primary,
            supporting,
            ..
        } => {
            let cited = citation(step);
            (judgment.role == step.role || judgment.other_roles.contains(&step.role))
                && (*primary == cited || supporting.contains(&cited))
        }
        Review::Unreviewed | Review::Deferred { .. } => false,
    };
    let mut by_role: Vec<(&UseRole, Vec<&RouteId>)> = vec![];
    for step in steps.iter().filter(|step| !held(step)) {
        match by_role.iter_mut().find(|(role, _)| **role == step.role) {
            Some((_, routes)) if routes.contains(&&step.route) => {}
            Some((_, routes)) => routes.push(&step.route),
            None => by_role.push((&step.role, vec![&step.route])),
        }
    }
    let (role, mut other_roles, mut reason, primary, mut supporting) = match review {
        Review::Judged {
            judgment,
            reason,
            primary,
            supporting,
        } => (
            judgment.role,
            judgment.other_roles,
            reason,
            primary,
            supporting,
        ),
        // Dependencies are judged or unreviewed; a deferred one would come
        // from no relationship, so the routes' judgment stands in for it too.
        Review::Unreviewed | Review::Deferred { .. } => (
            first.role.clone(),
            vec![],
            String::new(),
            citation(first),
            vec![],
        ),
    };
    for step in steps {
        if step.role != role && !other_roles.contains(&step.role) {
            other_roles.push(step.role.clone());
        }
        let cited = citation(step);
        if cited != primary && !supporting.contains(&cited) {
            supporting.push(cited);
        }
    }
    for (role, routes) in by_role {
        if !reason.is_empty() {
            reason.push('\n');
        }
        reason.push_str(&inherited(role, &routes));
    }
    Review::Judged {
        judgment: RouteDescription { role, other_roles },
        reason,
        primary,
        supporting,
    }
}

/// The sentence saying this dependency takes `role` from `routes`.
fn inherited(role: &UseRole, routes: &[&RouteId]) -> String {
    let names: Vec<&str> = routes.iter().map(|route| route.0.as_str()).collect();
    let (noun, verb) = match names.len() {
        1 => ("route", "travels"),
        _ => ("routes", "travel"),
    };
    let list = match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.join(""),
    };
    format!(
        "Takes the role {} from judged {noun} {list}, which {verb} along this dependency.",
        role_words(role)
    )
}

fn role_words(role: &UseRole) -> &str {
    match role {
        UseRole::DirectUse => "direct use",
        UseRole::Implements => "implements",
        UseRole::Wires => "wires",
        UseRole::SuppliesInput => "supplies input",
        UseRole::FullInjection => "full injection",
        UseRole::AdaptedInjection => "adapted injection",
        UseRole::Incidental => "incidental use",
        UseRole::Other(name) => name,
    }
}

#[cfg(test)]
mod tests;
