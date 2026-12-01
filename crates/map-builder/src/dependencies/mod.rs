//! Module-to-module dependencies, found from the graph's use facts and from
//! the hops of its routes. The crate documentation gives the rules.

use crate::BuildProblem;
use crate::citations::{fact_citation, route_citation};
use crate::points::{is_receiver, item_of, module_of};
use crate::reviews::Reviews;
use crate::route_roles;
use project_graph::{Endpoint, Fact, FactKind, GraphRef, ModuleId, ProjectGraph};
use project_map::{
    CitationId, DependencyId, HopLink, HopTarget, MapDependency, MapRoute, Review,
    RouteDescription, RouteId, Status,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Dependencies {
    found: BTreeMap<DependencyId, Vec<CitationId>>,
}

impl Dependencies {
    /// The dependencies the graph's use facts establish. Reports facts that
    /// name items the graph does not hold.
    pub(crate) fn from_facts(graph: &ProjectGraph, problems: &mut Vec<BuildProblem>) -> Self {
        let mut dependencies = Dependencies {
            found: BTreeMap::new(),
        };
        for (id, fact) in &graph.facts {
            for endpoint in [&fact.subject, &fact.object] {
                if let Some(item) = item_of(endpoint).filter(|item| !graph.items.contains_key(item))
                {
                    problems.push(BuildProblem::IncompleteGraph {
                        cited_by: GraphRef::from(id.clone()),
                        missing: GraphRef::from(item.clone()),
                    });
                }
            }
            for (user, used_endpoint) in fact_uses(graph, fact) {
                if let Some(used) = module_of(graph, used_endpoint) {
                    dependencies.add(dependency(user, used), fact_citation(id));
                }
            }
        }
        dependencies
    }

    /// How a hop from `sender` into `receiver` got there, recording the hop's
    /// facts as evidence for the dependency it travels along. `kinds` are the
    /// kinds of the hop's facts that the graph holds; when no dependency
    /// joins the modules yet, a read or a return among them makes the
    /// receiver use the sender.
    pub(crate) fn link(
        &mut self,
        sender: Option<&ModuleId>,
        receiver: &ModuleId,
        kinds: &[&FactKind],
        citations: &[CitationId],
    ) -> HopLink {
        let Some(sender) = sender else {
            return HopLink::FromOutside;
        };
        if sender == receiver {
            return HopLink::SameModule;
        }
        let receiver_uses = dependency(receiver, sender);
        let sender_uses = dependency(sender, receiver);
        let (link, id) = if self.found.contains_key(&receiver_uses) {
            (HopLink::ReceiverUsesSender, receiver_uses)
        } else if self.found.contains_key(&sender_uses) {
            (HopLink::SenderUsesReceiver, sender_uses)
        } else if kinds
            .iter()
            .any(|kind| matches!(kind, FactKind::Read | FactKind::Return))
        {
            (HopLink::ReceiverUsesSender, receiver_uses)
        } else {
            (HopLink::SenderUsesReceiver, sender_uses)
        };
        for citation in citations {
            self.add(id.clone(), citation.clone());
        }
        link
    }

    /// The map's dependencies, each reviewed by the relationships that apply
    /// to it and given the roles of the judged routes along it (see
    /// [`route_roles`]). A dependency still without a review, whose routes
    /// were all set aside, is set aside with their reasons.
    pub(crate) fn into_map(
        self,
        routes: &BTreeMap<RouteId, MapRoute>,
        reviews: &Reviews,
    ) -> BTreeMap<DependencyId, MapDependency> {
        // The routes along one dependency alone: hand-offs, and calls on the
        // value, whose every step along it is into a method's receiver.
        let mut single: BTreeMap<DependencyId, Vec<CitationId>> = BTreeMap::new();
        let mut calls: BTreeMap<DependencyId, Vec<CitationId>> = BTreeMap::new();
        let mut along: BTreeMap<DependencyId, Vec<&Review<RouteDescription>>> = BTreeMap::new();
        for (id, route) in routes {
            let travelled: BTreeSet<DependencyId> = (0..route.hops.len())
                .filter_map(|hop| route.hop_dependency(hop))
                .collect();
            for dependency in &travelled {
                along
                    .entry(dependency.clone())
                    .or_default()
                    .push(&route.description);
            }
            if let [only] = Vec::from_iter(travelled).as_slice() {
                let call_on_value = (0..route.hops.len())
                    .filter(|hop| route.hop_dependency(*hop).as_ref() == Some(only))
                    .all(|hop| match &route.hops[hop].to {
                        HopTarget::Project { point, .. } => is_receiver(point),
                        HopTarget::Outside(_) => false,
                    });
                let kind = match call_on_value {
                    true => &mut calls,
                    false => &mut single,
                };
                kind.entry(only.clone())
                    .or_default()
                    .push(route_citation(&project_graph::RouteId(id.0.clone())));
            }
        }
        let mut steps = route_roles::steps(routes);
        self.found
            .into_iter()
            .map(|(id, evidence)| {
                let handoffs = single.remove(&id).unwrap_or_default();
                let calls = calls.remove(&id).unwrap_or_default();
                let description = set_aside(
                    route_roles::with_steps(
                        reviews.for_dependency(&evidence, &handoffs, &calls),
                        &steps.remove(&id).unwrap_or_default(),
                    ),
                    &along.remove(&id).unwrap_or_default(),
                );
                let dependency = MapDependency {
                    status: Status::Observed,
                    evidence,
                    description,
                };
                (id, dependency)
            })
            .collect()
    }

    fn add(&mut self, id: DependencyId, citation: CitationId) {
        let evidence = self.found.entry(id).or_default();
        if !evidence.contains(&citation) {
            evidence.push(citation);
        }
    }
}

/// `review`, or for an unreviewed dependency whose routes `along` it were all
/// set aside, a deferral with their distinct reasons. A dependency with no
/// route, or with any route not set aside, keeps its review.
fn set_aside(
    review: Review<RouteDescription>,
    along: &[&Review<RouteDescription>],
) -> Review<RouteDescription> {
    if review != Review::Unreviewed || along.is_empty() {
        return review;
    }
    let mut reasons: Vec<&str> = vec![];
    for route in along {
        let Review::Deferred { reason } = route else {
            return review;
        };
        if !reasons.contains(&reason.as_str()) {
            reasons.push(reason);
        }
    }
    Review::Deferred {
        reason: reasons.join("\n"),
    }
}

/// The cross-module uses a fact establishes: each `(user, used_endpoint)`
/// pair where `user` is the project module whose code holds the use and
/// `used_endpoint` lies in another project module.
///
/// For most use facts, the subject's module uses the object. For `Implements`,
/// the build unit's module is the user (falling back to the subject's module
/// when the graph does not hold the unit), and it uses whichever of the
/// implementing type and contract lies in another project module.
pub(crate) fn fact_uses<'g>(
    graph: &'g ProjectGraph,
    fact: &'g Fact,
) -> Vec<(&'g ModuleId, &'g Endpoint)> {
    if !is_use_fact(&fact.kind) {
        return Vec::new();
    }
    if fact.kind == FactKind::Implements {
        let Some(user) = graph
            .units
            .get(&fact.unit)
            .map(|unit| &unit.module)
            .filter(|module| graph.modules.contains_key(*module))
            .or_else(|| module_of(graph, &fact.subject))
        else {
            return Vec::new();
        };
        let mut uses = Vec::new();
        for endpoint in [&fact.subject, &fact.object] {
            if let Some(used) = module_of(graph, endpoint)
                && used != user
            {
                uses.push((user, endpoint));
            }
        }
        return uses;
    }
    let (Some(user), Some(used)) = (
        module_of(graph, &fact.subject),
        module_of(graph, &fact.object),
    ) else {
        return Vec::new();
    };
    if user != used {
        vec![(user, &fact.object)]
    } else {
        Vec::new()
    }
}

/// Whether the fact records a use (an import, reference, implementation,
/// call or bound) rather than a value move between places.
fn is_use_fact(kind: &FactKind) -> bool {
    match kind {
        FactKind::DeclaredDependency
        | FactKind::Import { .. }
        | FactKind::Reexport { .. }
        | FactKind::TypeReference
        | FactKind::ValueReference
        | FactKind::Implements
        | FactKind::Call(_)
        | FactKind::ReceiverBound { .. } => true,
        FactKind::Construct
        | FactKind::Read
        | FactKind::Store
        | FactKind::Pass
        | FactKind::Return
        | FactKind::Coerce
        | FactKind::Capture => false,
    }
}

fn dependency(from: &ModuleId, to: &ModuleId) -> DependencyId {
    DependencyId {
        from: project_map::ModuleId(from.0.clone()),
        to: project_map::ModuleId(to.0.clone()),
    }
}

#[cfg(test)]
mod tests;
