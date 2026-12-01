//! The decision a human or model makes about a particular graph snapshot.
//! Evaluators receive the graph by reference. They judge each module, and
//! interpret the graph's evidence as relationships: what it means in the
//! architecture. The graph records how modules are joined in the code; a
//! relationship records what that means, and can draw on several routes. One
//! route can carry several relationships.
//!
//! A module the evaluation does not mention is unreviewed. An explicit
//! deferral records that it was considered and why it remains undecided.
//! Routes considered and set aside as carrying no relationship record their
//! reasons in `GraphEvaluation::set_aside`. A route should not be both cited
//! by a relationship and set aside.

mod clusters;

pub use clusters::{Clusters, DuplicateCluster};
use project_graph::{GraphId, GraphRef, ModuleId, ProjectGraph, RouteId};
use std::collections::BTreeMap;
use thiserror::Error;

pub trait GraphEvaluator {
    fn evaluate(&self, graph: &ProjectGraph) -> Result<GraphEvaluation, EvaluationError>;
}

/// Failure to obtain an evaluation, distinct from a decision to defer.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct EvaluationError {
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEvaluation {
    pub graph: GraphId,
    /// Cluster names from top to bottom; see [`Clusters`].
    pub clusters: Clusters,
    pub modules: BTreeMap<ModuleId, Decision<ModuleJudgment>>,
    /// Relationships found in the graph's evidence. A route can carry several
    /// relationships or none.
    pub relationships: Vec<Relationship>,
    /// Routes considered and set aside as carrying no relationship, with reasons.
    /// A route should not also be cited by a relationship.
    pub set_aside: BTreeMap<RouteId, String>,
}

/// Names one of the evaluation's clusters.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClusterName(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision<T> {
    Judged {
        judgment: T,
        /// Why the judgment was made, including how the cited evidence bears on it.
        reason: String,
        /// The things in the graph the judgment rests on.
        evidence: Vec<GraphRef>,
    },
    Deferred {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleJudgment {
    pub concern: String,
    pub kind: ModuleKind,
    /// Names an entry in the evaluation's clusters.
    pub cluster: ClusterName,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    Logic,
    Effect,
    Composition,
    Contract,
}

/// What some of the graph's evidence means in the architecture. The routes it
/// cites are the ones it interprets. For example, "B adapts A for C" cites the
/// route from A through B to C and the facts inside B that do the adapting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relationship {
    pub kind: RelationshipKind,
    /// Why the evidence means this, including how each citation bears on it.
    pub reason: String,
    pub evidence: Vec<GraphRef>,
}

/// What a relationship says one module is to another. Each is recorded on the
/// dependency between the two modules. Each variant says which way the map
/// draws it; where an implementation or value moves, the arrow follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelationshipKind {
    /// A module uses another's types, values or operations itself, including
    /// taking one of its types as a parameter type. Drawn from the module
    /// used to its user.
    DirectUse,
    /// A module implements a contract another defines. Drawn from the module
    /// that defines the contract to the implementer.
    Implements,
    /// A module receives an implementation from the module that implements
    /// it, for example by constructing it there. Drawn from the implementer
    /// to the module that receives the implementation.
    Wires,
    /// A module passes a value it obtained, such as one another module
    /// returned, into another module. Passing an implementation is `Wires` or
    /// an injection instead. Drawn from the module that passes the value to
    /// the module that receives it.
    SuppliesInput,
    /// A module injects an implementation into another module whole and
    /// unchanged. It got the implementation by `Wires` or from an earlier
    /// full injection. Who defines the contract does not matter. When the
    /// receiving module also uses the implementation itself, the pair has
    /// `DirectUse` too. Drawn from the module that injects to the module that
    /// receives it.
    FullInjection,
    /// A module adapts an implementation it got, for example by wrapping it
    /// to fit another contract, and injects the adapted one into another
    /// module. Drawn from the module that adapts and injects to the module
    /// that receives the adapted implementation.
    AdaptedInjection,
    /// A use beside the module's concern, such as logging. Drawn from the
    /// module used to its user.
    Incidental,
    /// None of the above; the text names it.
    Other(String),
}

/// A stand-in for consumers testing composition with a known graph and answer.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::*;

    pub struct FixedEvaluator(pub GraphEvaluation);

    impl GraphEvaluator for FixedEvaluator {
        fn evaluate(&self, graph: &ProjectGraph) -> Result<GraphEvaluation, EvaluationError> {
            if self.0.graph != graph.id {
                return Err(EvaluationError {
                    message: "fixture evaluation belongs to a different graph".into(),
                });
            }
            Ok(self.0.clone())
        }
    }
}

#[cfg(test)]
mod tests;
