//! The source evidence for one project build. Identifiers join records within
//! this snapshot. The implementation that builds the graph assigns them. It
//! gives each distinct path its own route: uses at different sites that
//! follow the same path share one route, which names every site and cites
//! every fact behind each hop. Paths that differ in any step stay separate,
//! even when their supplier and consumer coincide.
//! Route hops follow the capability or value from its origin toward a consumer.
//! Routes are how the graph groups its facts. A direct use, such as an import
//! or a call, is a route of one hop.
//!
//! `ProjectGrapher` is the contract for building a graph for a selected
//! build. Each language implements it end to end.

mod graph_ref;
mod grapher;

pub use graph_ref::{Cited, GraphRef};
#[cfg(any(test, feature = "testing"))]
pub use grapher::testing;
pub use grapher::{BuildSelection, GraphingError, ProjectGrapher};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GraphId(pub String);
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ModuleId(pub String);
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnitId(pub String);
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemId(pub String);
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FactId(pub String);
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RouteId(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectGraph {
    /// Identifies this evidence snapshot, including its source and build selection.
    pub id: GraphId,
    pub build: Build,
    pub modules: BTreeMap<ModuleId, Module>,
    pub units: BTreeMap<UnitId, BuildUnit>,
    pub items: BTreeMap<ItemId, Item>,
    pub facts: BTreeMap<FactId, Fact>,
    pub routes: BTreeMap<RouteId, Route>,
    /// Missing coverage can apply to a whole unit before any route is discovered.
    pub gaps: Vec<CoverageGap>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub project: String,
    /// Identifies the source snapshot, including local changes when applicable.
    pub source_revision: String,
    pub target: String,
    pub configuration: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub root: String,
}

/// A separately analyzed unit of a package, such as a test target with features.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildUnit {
    pub module: ModuleId,
    pub target: String,
    pub settings: BTreeMap<String, String>,
}

/// A project-relative path and a half-open range of UTF-8 byte offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSpan {
    pub file: String,
    pub bytes: std::ops::Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub module: ModuleId,
    pub name: String,
    pub kind: ItemKind,
    pub visibility: Visibility,
    /// Language-level declaration or signature when available.
    pub signature: Option<String>,
    pub declaration: Option<SourceSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Type,
    Value,
    Function,
    Method,
    Module,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Visibility {
    Exported,
    Internal,
    /// The analysis did not establish effective visibility.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Module(ModuleId),
    Item(ItemId),
    /// A named field, argument, capture or local within an item. Both
    /// graphers name a method's receiver, the value it is called on, `self`,
    /// and keep that name for receivers: the TypeScript grapher names a
    /// parameter, local or field written `self` in source `self (named)`.
    /// Other arguments are named as each language's grapher names them,
    /// such as `argument 1` in Rust.
    Place {
        owner: ItemId,
        projection: String,
    },
    /// The visible side of a handoff beyond the project.
    External(String),
    Unresolved(String),
}

/// A fact about two endpoints in one build unit. For a call, the subject is
/// the caller and the object is the called operation. For a value transfer
/// they are the source and destination. Several facts may cite one span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub unit: UnitId,
    pub subject: Endpoint,
    pub kind: FactKind,
    pub object: Endpoint,
    /// Build inventories and compiler-generated facts can lack source text.
    pub site: Option<SourceSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactKind {
    DeclaredDependency,
    Import {
        local_name: String,
        usage: ImportUse,
    },
    Reexport {
        exported_name: String,
    },
    TypeReference,
    ValueReference,
    Implements,
    Call(Dispatch),
    /// The object identifies a receiver item or its package at this call.
    /// A receiver bound can be known even when its handoff route is incomplete.
    ReceiverBound {
        call: FactId,
        basis: ReceiverBasis,
    },
    Construct,
    Store,
    Read,
    Pass,
    Return,
    Coerce,
    Capture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportUse {
    Unused,
    TypeOnly,
    Value,
    Undetermined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiverBasis {
    SelectedByCompiler,
    UniqueInClosedBuild,
    /// The build admits this provider; reaching the call requires a witness.
    BuildCandidate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dispatch {
    Direct,
    SelectedImplementation,
    Contract,
    Indirect,
    Foreign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The uses being explained, when known: one for each site whose value
    /// follows this path. Alternative and stopped traces can belong to the
    /// same call site; a supply with no known use has none.
    pub use_sites: Vec<FactId>,
    pub origin: Endpoint,
    pub hops: Vec<Hop>,
    pub end: RouteEnd,
}

/// The previous hop (or the route origin) supplies the starting endpoint.
/// Each cited fact retains its original source orientation and location.
/// A hop cites several facts when uses at several sites take the same step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hop {
    pub to: Endpoint,
    /// At least one.
    pub facts: Vec<FactId>,
    pub support: Support,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Support {
    /// Established for this build. Execution at runtime is a separate question.
    Established,
    Possible {
        condition: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteEnd {
    ReachedUse,
    /// The last explained endpoint can be the origin if no hop was recovered.
    /// `at` cites, for each use that stopped this way, where it stopped.
    Stopped {
        at: Vec<FactId>,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverageGap {
    pub unit: Option<UnitId>,
    pub site: Option<SourceSpan>,
    pub reason: String,
}
