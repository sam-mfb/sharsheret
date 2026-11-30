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
//!   joins its two modules. The route's first step between modules, when the
//!   receiver uses the sender, is the receiver taking the implementation
//!   from its implementer: wires, for a route judged with wires or an
//!   injection. A step where the sender uses the receiver is the sender
//!   passing something into the receiver: the route's injection or supplied
//!   input. Any other step takes no role.
//!
//! A dependency without a judgment becomes judged by these steps, resting on
//! the routes they come from. A judged dependency keeps its role and gains
//! the missing roles as other roles, the routes as supporting citations and
//! the routes' reasons.

use crate::citations::route_citation;
use project_map::{
    CitationId, DependencyId, HopLink, HopTarget, MapRoute, Review, RouteDescription, RouteId,
    UseRole,
};
use std::collections::BTreeMap;

/// A role one judged route gives a dependency it travels along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub role: UseRole,
    pub route: CitationId,
    pub reason: String,
}

/// The roles each dependency takes from the judged routes along it, in
/// route order.
pub(crate) fn steps(routes: &BTreeMap<RouteId, MapRoute>) -> BTreeMap<DependencyId, Vec<Step>> {
    let mut found: BTreeMap<DependencyId, Vec<Step>> = BTreeMap::new();
    for (id, route) in routes {
        let Review::Judged {
            judgment, reason, ..
        } = &route.description
        else {
            continue;
        };
        let route_role = std::iter::once(&judgment.role)
            .chain(&judgment.other_roles)
            .find(|role| moves(role));
        let citation = route_citation(&project_graph::RouteId(id.0.clone()));
        let mut first = true;
        for (index, hop) in route.hops.iter().enumerate() {
            let Some(dependency) = route.hop_dependency(index) else {
                continue;
            };
            let HopTarget::Project { link, .. } = &hop.to else {
                continue;
            };
            let role = match (&hop.role, route_role) {
                (Some(own), _) if moves(own) => Some(own.clone()),
                (_, Some(route_role)) => step_role(route_role, link, first),
                _ => None,
            };
            first = false;
            if let Some(role) = role {
                found.entry(dependency).or_default().push(Step {
                    role,
                    route: citation.clone(),
                    reason: reason.clone(),
                });
            }
        }
    }
    found
}

/// The role of a step of a route judged `route_role`, from how the step's
/// hop joins its modules and whether it is the route's first step.
fn step_role(route_role: &UseRole, link: &HopLink, first: bool) -> Option<UseRole> {
    match (route_role, link) {
        (
            UseRole::Wires | UseRole::FullInjection | UseRole::AdaptedInjection,
            HopLink::ReceiverUsesSender,
        ) if first => Some(UseRole::Wires),
        (
            UseRole::FullInjection | UseRole::AdaptedInjection | UseRole::SuppliesInput,
            HopLink::SenderUsesReceiver,
        ) => Some(route_role.clone()),
        _ => None,
    }
}

/// Whether in this role an implementation or value moves from one module to
/// another.
fn moves(role: &UseRole) -> bool {
    matches!(
        role,
        UseRole::Wires
            | UseRole::FullInjection
            | UseRole::AdaptedInjection
            | UseRole::SuppliesInput
    )
}

/// `review` with the roles, routes and reasons of `steps` added.
pub(crate) fn with_steps(
    review: Review<RouteDescription>,
    steps: &[Step],
) -> Review<RouteDescription> {
    let Some(first) = steps.first() else {
        return review;
    };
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
            first.route.clone(),
            vec![],
        ),
    };
    for step in steps {
        if step.role != role && !other_roles.contains(&step.role) {
            other_roles.push(step.role.clone());
        }
        if step.route != primary && !supporting.contains(&step.route) {
            supporting.push(step.route.clone());
        }
        if !reason.contains(&step.reason) {
            if !reason.is_empty() {
                reason.push('\n');
            }
            reason.push_str(&step.reason);
        }
    }
    Review::Judged {
        judgment: RouteDescription { role, other_roles },
        reason,
        primary,
        supporting,
    }
}

#[cfg(test)]
mod tests;
