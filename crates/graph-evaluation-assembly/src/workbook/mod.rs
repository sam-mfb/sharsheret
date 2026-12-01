//! Presents a graph as a workbook: pieces an agent can read one at a time,
//! and an index of every handle an answer may cite. The workbook holds only
//! text and identifiers, so it can be written out and read back without the
//! graph. Answers are checked against it.
//!
//! Pieces come in three sorts. A module piece covers one module and asks for
//! its decision. The clusters piece asks for the cluster list, or states it
//! when the list is fixed in advance. A routes piece
//! covers the routes between two modules, or the routes that stay in one
//! module or leave it for points outside the project, and asks for the
//! relationships those routes carry.

mod render;

use graph_evaluator::{ClusterName, Clusters};
use project_graph::{Endpoint, FactKind, ModuleId, ProjectGraph, RouteId, SourceSpan, UnitId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use render::{ByteOffsets, SourceLines};

/// A graph presented for evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workbook {
    /// The `GraphId` of the presented graph.
    pub graph: String,
    pub project: String,
    /// Module pieces, then the clusters piece, then routes pieces.
    pub pieces: Vec<Piece>,
    /// Every module, by identifier, with its name.
    pub modules: BTreeMap<String, String>,
    /// Every handle an answer may cite as evidence.
    pub refs: BTreeMap<String, RefInfo>,
    /// The clusters from top to bottom, when they were fixed in advance.
    /// `None` means the answers propose the list.
    #[serde(default)]
    pub fixed_clusters: Option<Vec<String>>,
    /// Which modules each module uses, by module identifier, each with one
    /// fact that shows the use. Matches the rule `map-builder` uses to draw
    /// dependency arrows: for most use facts the subject's module uses the
    /// object's module; for `Implements`, the build unit's module uses
    /// whichever of the implementing type and contract lies in another module.
    #[serde(default)]
    pub uses: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub id: PieceId,
    pub title: String,
    pub subject: PieceSubject,
    /// The piece's text. A long piece has several pages.
    pub pages: Vec<String>,
}

/// Names a piece, such as `module/core`, `clusters` or `routes/core+web`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PieceId(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "sort", rename_all = "kebab-case")]
pub enum PieceSubject {
    Module {
        module: String,
    },
    Clusters,
    Routes {
        /// The one or two modules the piece is about.
        modules: Vec<String>,
        /// The handles of its routes.
        routes: Vec<String>,
    },
}

/// What the checks need to know about a citable handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefInfo {
    /// Project modules the cited thing lies in or passes through.
    pub modules: BTreeSet<String>,
    /// The kinds of the facts it is or contains, such as `implements`.
    pub fact_kinds: BTreeSet<String>,
    /// A full description for `show`.
    pub detail: String,
    /// A shorter description, for a route whose full one names more facts
    /// than a piece lists. Pieces show it in place of `detail`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Set for a route whose first hop stays in the origin module (the
    /// implementer constructing or coercing its own item) and whose first
    /// cross-module step is pushed by that origin module into another module
    /// rather than pulled by the receiver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_constructed: Option<SelfConstructed>,
    /// For a route: the fact handles of each hop that hands the value from
    /// one project module into another (skipping steps into a method's
    /// receiver `self`), one hop after another. The check looks among them
    /// for the hop an adapted injection marks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step_facts: Vec<Vec<String>>,
    /// Distinct `(from, to)` project module pairs crossed only by steps into
    /// a method's receiver (`self`). Set for a route that crosses between
    /// project modules only via `self` (with no real cross-module hand-off),
    /// and for a cross-module value-move fact whose target is `self`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receiver_only_steps: Vec<(String, String)>,
}

/// The first cross-module step of a route that starts at the implementer's own
/// construction and pushes the value directly into another module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfConstructed {
    /// The origin module (the implementer).
    pub origin: String,
    /// The first other module the route enters.
    pub receiver: String,
    /// The fact handles of that first cross-module hop.
    pub first_step_facts: Vec<String>,
    /// Whether the route crosses into another module again after `receiver`.
    pub passes_on: bool,
}

impl RefInfo {
    /// The description to show among others: the summary when there is one.
    pub fn brief_detail(&self) -> &str {
        self.summary.as_deref().unwrap_or(&self.detail)
    }
}

/// How to present a graph.
pub struct Presentation<'a> {
    /// The most routes listed on one page of a piece.
    pub page_size: usize,
    pub source: &'a dyn SourceLines,
    /// How a reader invokes the answer commands, such as `sst eval`. With
    /// `None`, pieces hold the evidence and the request without command lines.
    pub command: Option<&'a str>,
    pub clusters: &'a ClusterPlan,
}

/// What the evaluator is told about clusters before it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClusterPlan {
    fixed: Option<Clusters>,
    previous: BTreeMap<String, String>,
}

/// Why a list cannot be fixed as the clusters.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidClusterList {
    #[error("the cluster list is empty")]
    Empty,
    #[error("a cluster name is blank")]
    Blank,
    #[error("cluster {0:?} is listed more than once")]
    Repeated(String),
}

impl ClusterPlan {
    /// No fixed list and no hints: the answers propose the clusters.
    pub fn proposed() -> Self {
        ClusterPlan {
            fixed: None,
            previous: BTreeMap::new(),
        }
    }

    /// The clusters fixed in advance, from top to bottom, so every module
    /// judgment must name one of them. `previous` gives each module's
    /// cluster in an earlier evaluation, by module identifier, which module
    /// pieces show as a hint. Fails on an empty list, a blank name or a
    /// name listed twice.
    pub fn fixed(
        names: Vec<String>,
        previous: BTreeMap<String, String>,
    ) -> Result<Self, InvalidClusterList> {
        if names.is_empty() {
            return Err(InvalidClusterList::Empty);
        }
        if names.iter().any(|name| name.trim().is_empty()) {
            return Err(InvalidClusterList::Blank);
        }
        let clusters = Clusters::new(names.into_iter().map(ClusterName).collect())
            .map_err(|repeated| InvalidClusterList::Repeated(repeated.0.0))?;
        Ok(ClusterPlan {
            fixed: Some(clusters),
            previous,
        })
    }

    /// The fixed clusters, from top to bottom, if there are any.
    pub fn fixed_clusters(&self) -> Option<&Clusters> {
        self.fixed.as_ref()
    }

    /// Each module's cluster in an earlier evaluation, by module identifier.
    pub fn previous(&self) -> &BTreeMap<String, String> {
        &self.previous
    }

    /// The fixed names as text, as the workbook stores them.
    fn fixed_names(&self) -> Option<Vec<String>> {
        self.fixed
            .as_ref()
            .map(|clusters| clusters.iter().map(|c| c.0.clone()).collect())
    }
}

impl PieceId {
    pub fn module(module: &str) -> PieceId {
        PieceId(format!("module/{module}"))
    }

    pub fn clusters() -> PieceId {
        PieceId("clusters".into())
    }
}

impl Workbook {
    pub fn piece(&self, id: &PieceId) -> Option<&Piece> {
        self.pieces.iter().find(|piece| &piece.id == id)
    }

    /// The routes piece that holds a route, by the route's handle.
    pub fn piece_of_route(&self, route: &str) -> Option<&Piece> {
        self.pieces.iter().find(|piece| match &piece.subject {
            PieceSubject::Routes { routes, .. } => routes.iter().any(|r| r == route),
            _ => false,
        })
    }

    /// Resolves a route written either as its workbook handle (`route:<id>`)
    /// or as its graph / `map.toml` identifier (`<id>`, such as `route:8151`
    /// when the workbook handle is `route:route:8151`) to the canonical
    /// workbook handle.
    pub fn route_handle(&self, text: &str) -> Option<String> {
        if self.piece_of_route(text).is_some() {
            return Some(text.to_string());
        }
        let prefixed = format!("route:{text}");
        if self.piece_of_route(&prefixed).is_some() {
            return Some(prefixed);
        }
        None
    }
}

pub fn present(graph: &ProjectGraph, presentation: &Presentation) -> Workbook {
    let text = render::Renderer::new(
        graph,
        presentation.source,
        presentation.command,
        presentation.clusters,
    );
    let uses = uses(graph);
    let refs = refs(graph, &uses, &text);
    let groups = route_groups(graph);

    let piece_of: BTreeMap<RouteId, String> = groups
        .iter()
        .flat_map(|(modules, routes)| {
            let id = routes_piece_id(modules);
            routes.iter().map(move |route| (route.clone(), id.clone()))
        })
        .collect();

    let mut pieces = Vec::new();
    for (id, module) in &graph.modules {
        let touching: Vec<&RouteId> = graph
            .routes
            .keys()
            .filter(|route| refs[&route_handle(route)].modules.contains(&id.0))
            .collect();
        pieces.push(Piece {
            id: PieceId::module(&id.0),
            title: format!("Module {}", module.name),
            subject: PieceSubject::Module {
                module: id.0.clone(),
            },
            pages: text.module_pages(id, &touching, &piece_of, presentation.page_size),
        });
    }
    pieces.push(Piece {
        id: PieceId::clusters(),
        title: "Clusters".into(),
        subject: PieceSubject::Clusters,
        pages: vec![text.clusters_page()],
    });
    for (modules, routes) in &groups {
        let names: Vec<String> = modules.iter().map(|m| text.module_name(m)).collect();
        pieces.push(Piece {
            id: PieceId(routes_piece_id(modules)),
            title: match names.as_slice() {
                [one] => format!("Routes within or leaving {one}"),
                _ => format!("Routes between {}", names.join(" and ")),
            },
            subject: PieceSubject::Routes {
                modules: modules.iter().map(|m| m.0.clone()).collect(),
                routes: routes.iter().map(route_handle).collect(),
            },
            pages: text.routes_pages(modules, routes, presentation.page_size),
        });
    }

    Workbook {
        graph: graph.id.0.clone(),
        project: graph.build.project.clone(),
        pieces,
        modules: graph
            .modules
            .iter()
            .map(|(id, module)| (id.0.clone(), module.name.clone()))
            .collect(),
        refs,
        fixed_clusters: presentation.clusters.fixed_names(),
        uses,
    }
}

/// Which modules each module uses, each with the first fact that shows it.
fn uses(graph: &ProjectGraph) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut uses: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let in_graph = |endpoint| {
        endpoint_module(graph, endpoint).filter(|module| graph.modules.contains_key(module))
    };
    let mut record = |user: ModuleId, used: ModuleId, id: &project_graph::FactId| {
        if user != used {
            uses.entry(user.0)
                .or_default()
                .entry(used.0)
                .or_insert_with(|| format!("fact:{}", id.0));
        }
    };
    for (id, fact) in &graph.facts {
        if !is_use_fact(&fact.kind) {
            continue;
        }
        if fact.kind == FactKind::Implements {
            let Some(user) = unit_module(graph, &fact.unit)
                .filter(|module| graph.modules.contains_key(module))
                .or_else(|| in_graph(&fact.subject))
            else {
                continue;
            };
            for endpoint in [&fact.subject, &fact.object] {
                if let Some(used) = in_graph(endpoint) {
                    record(user.clone(), used, id);
                }
            }
            continue;
        }
        let (Some(user), Some(used)) = (in_graph(&fact.subject), in_graph(&fact.object)) else {
            continue;
        };
        record(user, used, id);
    }
    uses
}

/// Whether a fact of this kind records a use rather than a value move. This
/// matches the rule map-builder uses to draw an arrow from one module to
/// another.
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

fn routes_piece_id(modules: &[ModuleId]) -> String {
    let names: Vec<&str> = modules.iter().map(|m| m.0.as_str()).collect();
    format!("routes/{}", names.join("+"))
}

fn route_handle(route: &RouteId) -> String {
    format!("route:{}", route.0)
}

fn refs(
    graph: &ProjectGraph,
    uses: &BTreeMap<String, BTreeMap<String, String>>,
    text: &render::Renderer,
) -> BTreeMap<String, RefInfo> {
    let mut refs = BTreeMap::new();
    for (id, item) in &graph.items {
        refs.insert(
            format!("item:{}", id.0),
            RefInfo {
                modules: BTreeSet::from([item.module.0.clone()]),
                fact_kinds: BTreeSet::new(),
                detail: text.item_detail(id),
                summary: None,
                self_constructed: None,
                step_facts: vec![],
                receiver_only_steps: vec![],
            },
        );
    }
    for (id, fact) in &graph.facts {
        let mut modules = BTreeSet::new();
        modules.extend(unit_module(graph, &fact.unit));
        modules.extend(endpoint_module(graph, &fact.subject));
        modules.extend(endpoint_module(graph, &fact.object));
        let receiver_only_steps = if !is_use_fact(&fact.kind) && is_receiver(&fact.object) {
            match (
                endpoint_module(graph, &fact.subject).filter(|m| graph.modules.contains_key(m)),
                endpoint_module(graph, &fact.object).filter(|m| graph.modules.contains_key(m)),
            ) {
                (Some(from), Some(to)) if from != to => vec![(from.0, to.0)],
                _ => vec![],
            }
        } else {
            vec![]
        };
        refs.insert(
            format!("fact:{}", id.0),
            RefInfo {
                modules: modules.into_iter().map(|m| m.0).collect(),
                fact_kinds: BTreeSet::from([fact_kind_slug(&fact.kind).to_string()]),
                detail: text.fact_detail(id),
                summary: None,
                self_constructed: None,
                step_facts: vec![],
                receiver_only_steps,
            },
        );
    }
    for (id, route) in &graph.routes {
        let mut modules: BTreeSet<ModuleId> = route_modules(graph, id).into_iter().collect();
        let mut fact_kinds = BTreeSet::new();
        let facts = route
            .hops
            .iter()
            .flat_map(|hop| &hop.facts)
            .chain(&route.use_sites);
        for fact in facts.filter_map(|id| graph.facts.get(id)) {
            modules.extend(unit_module(graph, &fact.unit));
            fact_kinds.insert(fact_kind_slug(&fact.kind).to_string());
        }
        let detail = text.route_detail(id, render::Length::Full);
        refs.insert(
            route_handle(id),
            RefInfo {
                modules: modules.into_iter().map(|m| m.0).collect(),
                fact_kinds,
                summary: Some(text.route_detail(id, render::Length::Summary))
                    .filter(|summary| *summary != detail),
                detail,
                self_constructed: self_constructed(graph, uses, route),
                step_facts: step_facts(graph, route),
                receiver_only_steps: receiver_only_steps(graph, route),
            },
        );
    }
    refs
}

/// The place projection both graphers reserve for a method's receiver: the
/// value the method is called on.
const RECEIVER_PROJECTION: &str = "self";

/// Whether `endpoint` is a method's receiver (`projection == "self"`).
fn is_receiver(endpoint: &Endpoint) -> bool {
    matches!(endpoint, Endpoint::Place { projection, .. } if projection == RECEIVER_PROJECTION)
}

/// If `route` starts in a project module, stays in that module on its first
/// hop (constructing or coercing its own item), and its first cross-module
/// step pushes the value into another project module rather than the receiver
/// pulling it from the implementer, returns the details of that step.
/// Steps into a method's receiver (`self`) are calls on the value, not
/// hand-offs, so they are skipped here.
fn self_constructed(
    graph: &ProjectGraph,
    uses: &BTreeMap<String, BTreeMap<String, String>>,
    route: &project_graph::Route,
) -> Option<SelfConstructed> {
    let origin = endpoint_module(graph, &route.origin).filter(|m| graph.modules.contains_key(m))?;
    let first_hop = route.hops.first()?;
    let first_hop_module =
        endpoint_module(graph, &first_hop.to).filter(|m| graph.modules.contains_key(m))?;
    if first_hop_module != origin {
        return None;
    }
    let mut sender = Some(origin.clone());
    let mut first_cross: Option<(ModuleId, Vec<String>)> = None;
    for hop in &route.hops {
        let to = endpoint_module(graph, &hop.to).filter(|m| graph.modules.contains_key(m));
        if let (Some(from), Some(to_mod)) = (&sender, &to)
            && from != to_mod
        {
            if is_receiver(&hop.to) {
                first_cross.as_ref()?;
                sender = to;
                continue;
            }
            if let Some((receiver, first_step_facts)) = first_cross {
                return Some(SelfConstructed {
                    origin: origin.0,
                    receiver: receiver.0,
                    first_step_facts,
                    passes_on: true,
                });
            }
            // Match map-builder's link rule: if the receiver uses the sender
            // (or pulls via read/return with no use fact either way), the
            // receiver wired the implementation from its implementer.
            let receiver_uses_sender = uses
                .get(&to_mod.0)
                .is_some_and(|used| used.contains_key(&from.0));
            let sender_uses_receiver = uses
                .get(&from.0)
                .is_some_and(|used| used.contains_key(&to_mod.0));
            let read_or_return = hop.facts.iter().any(|id| {
                graph
                    .facts
                    .get(id)
                    .is_some_and(|f| matches!(f.kind, FactKind::Read | FactKind::Return))
            });
            let pulled_by_receiver =
                receiver_uses_sender || (!sender_uses_receiver && read_or_return);
            if pulled_by_receiver {
                return None;
            }
            let facts = hop
                .facts
                .iter()
                .map(|id| format!("fact:{}", id.0))
                .collect();
            first_cross = Some((to_mod.clone(), facts));
        } else if first_cross.is_none() && to.is_none() {
            return None;
        }
        sender = to;
    }
    first_cross.map(|(receiver, first_step_facts)| SelfConstructed {
        origin: origin.0,
        receiver: receiver.0,
        first_step_facts,
        passes_on: false,
    })
}

/// Groups routes by the first and last project modules along them. A route
/// with one project module along it is grouped under that module alone. A
/// route with none is grouped under the module of its facts' build units.
fn route_groups(graph: &ProjectGraph) -> BTreeMap<Vec<ModuleId>, Vec<RouteId>> {
    let mut groups: BTreeMap<Vec<ModuleId>, Vec<RouteId>> = BTreeMap::new();
    for (id, route) in &graph.routes {
        let along = route_modules(graph, id);
        let key = match (along.first(), along.last()) {
            (Some(first), Some(last)) if first != last => {
                let mut pair = vec![first.clone(), last.clone()];
                pair.sort();
                pair
            }
            (Some(only), _) => vec![only.clone()],
            _ => route
                .hops
                .iter()
                .flat_map(|hop| &hop.facts)
                .filter_map(|fact| graph.facts.get(fact))
                .find_map(|fact| unit_module(graph, &fact.unit))
                .into_iter()
                .collect(),
        };
        groups.entry(key).or_default().push(id.clone());
    }
    groups
}

/// The facts of each hop of `route` that hands the value from one project
/// module into another, skipping steps into a method's receiver (`self`).
fn step_facts(graph: &ProjectGraph, route: &project_graph::Route) -> Vec<Vec<String>> {
    let mut steps = vec![];
    let mut sender =
        endpoint_module(graph, &route.origin).filter(|m| graph.modules.contains_key(m));
    for hop in &route.hops {
        let receiver = endpoint_module(graph, &hop.to).filter(|m| graph.modules.contains_key(m));
        if let (Some(from), Some(to)) = (&sender, &receiver)
            && from != to
            && !is_receiver(&hop.to)
        {
            steps.push(
                hop.facts
                    .iter()
                    .map(|id| format!("fact:{}", id.0))
                    .collect(),
            );
        }
        sender = receiver;
    }
    steps
}

/// For a route whose cross-module steps between project modules all land on a
/// method's receiver (`self`), returns the distinct `(from, to)` module pairs
/// those steps cross, in hop order. Returns empty if the route has any real
/// cross-module hand-off or never crosses between project modules.
fn receiver_only_steps(
    graph: &ProjectGraph,
    route: &project_graph::Route,
) -> Vec<(String, String)> {
    let mut sender =
        endpoint_module(graph, &route.origin).filter(|m| graph.modules.contains_key(m));
    let mut receiver_steps = vec![];
    for hop in &route.hops {
        let receiver = endpoint_module(graph, &hop.to).filter(|m| graph.modules.contains_key(m));
        if let (Some(from), Some(to)) = (&sender, &receiver)
            && from != to
        {
            if !is_receiver(&hop.to) {
                return vec![];
            }
            let pair = (from.0.clone(), to.0.clone());
            if !receiver_steps.contains(&pair) {
                receiver_steps.push(pair);
            }
        }
        sender = receiver;
    }
    receiver_steps
}

/// Project modules along a route's endpoints, in order, without repeats in a row.
fn route_modules(graph: &ProjectGraph, id: &RouteId) -> Vec<ModuleId> {
    let route = &graph.routes[id];
    let mut along: Vec<ModuleId> = Vec::new();
    let points = std::iter::once(&route.origin).chain(route.hops.iter().map(|hop| &hop.to));
    for module in points.filter_map(|point| endpoint_module(graph, point)) {
        if along.last() != Some(&module) {
            along.push(module);
        }
    }
    along
}

fn endpoint_module(graph: &ProjectGraph, endpoint: &Endpoint) -> Option<ModuleId> {
    match endpoint {
        Endpoint::Module(id) => Some(id.clone()),
        Endpoint::Item(id) | Endpoint::Place { owner: id, .. } => {
            graph.items.get(id).map(|item| item.module.clone())
        }
        Endpoint::External(_) | Endpoint::Unresolved(_) => None,
    }
}

fn unit_module(graph: &ProjectGraph, unit: &UnitId) -> Option<ModuleId> {
    graph.units.get(unit).map(|unit| unit.module.clone())
}

/// A short name for a fact kind, used in the index and in checks.
pub fn fact_kind_slug(kind: &FactKind) -> &'static str {
    match kind {
        FactKind::DeclaredDependency => "declared-dependency",
        FactKind::Import { .. } => "import",
        FactKind::Reexport { .. } => "reexport",
        FactKind::TypeReference => "type-reference",
        FactKind::ValueReference => "value-reference",
        FactKind::Implements => "implements",
        FactKind::Call(_) => "call",
        FactKind::ReceiverBound { .. } => "receiver-bound",
        FactKind::Construct => "construct",
        FactKind::Store => "store",
        FactKind::Read => "read",
        FactKind::Pass => "pass",
        FactKind::Return => "return",
        FactKind::Coerce => "coerce",
        FactKind::Capture => "capture",
    }
}

/// Where a span lies, for people to read.
pub(crate) fn span_text(source: &dyn SourceLines, span: &SourceSpan) -> String {
    match source.lines(span) {
        Some((first, last)) if first == last => format!("{}:{first}", span.file),
        Some((first, last)) => format!("{}:{first}-{last}", span.file),
        None => format!(
            "{} bytes {}..{}",
            span.file, span.bytes.start, span.bytes.end
        ),
    }
}

#[cfg(test)]
mod tests;
