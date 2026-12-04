//! The page's own representation of a map. The browser script reads this
//! shape; nothing outside map-web depends on it. Identifiers become plain
//! JSON strings here.

use project_map::{
    CitationId, DependencyId, EvidenceKind, HopLink, HopSupport, HopTarget, ItemKind, Location,
    MapEvidence, MapRouteEnd, ModuleDescription, ModuleId, ModuleKind, OutsidePoint, ProjectMap,
    ProjectPoint, Review, RouteDescription, RouteId, RoutePoint, Status, UseRole,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The band for modules whose review assigns no layer listed by the map.
pub const UNASSIGNED_LAYER: &str = "Unassigned";

#[derive(Debug, Serialize)]
pub struct View {
    pub meta: Meta,
    pub layers: Vec<String>,
    /// Distinct repositories shown on the map when any module belongs to
    /// another repository than the map's own project (the map's own project
    /// first if any module belongs to it, then other repositories sorted).
    /// Empty when every module belongs to the map's own project.
    pub repositories: Vec<String>,
    pub crates: Vec<Crate>,
    pub edges: Vec<Edge>,
    /// Contract modules keyed to the implementations drawn beneath them,
    /// in each view.
    pub groups: Groups,
    pub routes: Vec<Route>,
    /// Each distinct route review once. Many routes share one review: a
    /// relationship citing 150 routes gives each the same reason and
    /// citations. A route names its review by its index here.
    pub route_reviews: Vec<ReviewView>,
    pub route_counts: RouteCountsByView,
    pub evidence: BTreeMap<String, Evidence>,
    pub gaps: Vec<Evidence>,
    /// Lines the page shows above the map, such as a draft's layer
    /// warnings. Empty for most maps.
    pub warnings: Vec<String>,
}

/// Route review totals for each displayed view, separate from module deferrals.
#[derive(Debug, Serialize)]
pub struct RouteCountsByView {
    pub current: RouteCounts,
    pub planned: RouteCounts,
    pub changes: RouteCounts,
}

#[derive(Debug, Serialize, Default)]
pub struct RouteCounts {
    pub judged: usize,
    pub set_aside: usize,
    pub unreviewed: usize,
}

fn route_counts(routes: &[Route], reviews: &[ReviewView], show: Show) -> RouteCounts {
    let mut counts = RouteCounts::default();
    for route in routes.iter().filter(|r| show.shows(r.status)) {
        let review = match (&route.update, show) {
            (Some(update), Show::Planned | Show::Changes) => &update.review,
            _ => &reviews[route.review],
        };
        match review.status {
            "judged" => counts.judged += 1,
            "set_aside" => counts.set_aside += 1,
            _ => counts.unreviewed += 1,
        }
    }
    counts
}

/// The groups each view draws. A view shows some statuses, and takes an
/// update's new judgment except in `current`, so its groups can differ.
#[derive(Debug, Serialize)]
pub struct Groups {
    pub current: BTreeMap<String, Vec<String>>,
    pub planned: BTreeMap<String, Vec<String>>,
    pub changes: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct Meta {
    pub project: String,
    /// Absent when the map holds only proposals.
    pub source: Option<SourceMeta>,
}

#[derive(Debug, Serialize)]
pub struct SourceMeta {
    pub graph_id: String,
    pub revision: String,
    pub target: String,
    pub configuration: String,
}

#[derive(Debug, Serialize)]
pub struct Crate {
    pub name: String,
    /// "observed", "addition", "update" or "removal".
    pub status: &'static str,
    /// The repository this module belongs to, when outside the map's own
    /// project. `None` means the map's own project.
    pub repository: Option<String>,
    /// A ModuleKind slug, or "unreviewed" when the module has no judgment.
    pub kind: String,
    pub layer: String,
    pub concern: String,
    /// Draws the program's show and hide control on its box.
    pub program: bool,
    pub surface: Vec<SurfaceItem>,
    /// The module as found in code, or as proposed for an addition.
    pub review: ReviewView,
    /// A proposed update's new judgment.
    pub update: Option<CrateUpdate>,
}

/// A module's proposed update: its judgment after the update, and what changes.
#[derive(Debug, Serialize)]
pub struct CrateUpdate {
    pub kind: String,
    pub layer: String,
    pub concern: String,
    pub review: ReviewView,
    pub changes: Vec<Change>,
}

/// A dependency's or route's proposed update: its roles after the update,
/// and what changes.
#[derive(Debug, Serialize)]
pub struct ConnectionUpdate {
    pub roles: Vec<String>,
    pub other_roles: Vec<String>,
    pub detail: String,
    /// For a dependency: its arrows after the update. Empty for a route.
    pub arrows: Vec<Arrow>,
    /// For a route: whether it is drawn as an injection after the update.
    pub injection: bool,
    pub review: ReviewView,
    pub changes: Vec<Change>,
}

/// One field an update changes, in words for the panel.
#[derive(Debug, Serialize)]
pub struct Change {
    pub field: &'static str,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Serialize)]
pub struct SurfaceItem {
    pub name: String,
    pub kind: &'static str,
    pub signature: Option<String>,
    pub location: Option<LocationView>,
    /// The other modules that use the item, sorted. Empty when none does.
    pub used_by: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Edge {
    /// "observed", "addition", "update" or "removal".
    pub status: &'static str,
    pub from: String,
    pub to: String,
    /// Role slugs, primary first. An edge without a judgment has "unreviewed".
    pub roles: Vec<String>,
    /// The names of any `Other` roles, in order.
    pub other_roles: Vec<String>,
    /// The arrows drawn for this dependency; see [`arrows`].
    pub arrows: Vec<Arrow>,
    /// Per-view arrows when route proposals change a `wires` arrow's direction
    /// across Current, Planned and Changes without changing this dependency's
    /// own judgment (or when Planned and Changes differ).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrows_by_view: Option<ArrowsByView>,
    pub detail: String,
    pub evidence: Vec<String>,
    /// The one-hop routes whose hop travels along this arrow: the direct
    /// uses it summarizes. The panel lists them under the arrow rather than
    /// among the routes.
    pub routes: Vec<String>,
    pub review: ReviewView,
    pub update: Option<ConnectionUpdate>,
}

/// One edge's arrows for each of the page's three views, when route proposals
/// change the direction of a `wires` arrow between views.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArrowsByView {
    pub current: Vec<Arrow>,
    pub planned: Vec<Arrow>,
    pub changes: Vec<Arrow>,
}

/// One arrow on the map: some of a dependency's roles, drawn from `tail`
/// to `head`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Arrow {
    /// Role slugs, in the dependency's order.
    pub roles: Vec<String>,
    pub tail: String,
    pub head: String,
}

#[derive(Debug, Serialize)]
pub struct Route {
    pub id: String,
    /// "observed", "addition", "update" or "removal".
    pub status: &'static str,
    /// Project modules along the route, origin first, without repeats in a row.
    pub modules: Vec<String>,
    pub origin: PointView,
    /// What travels along the route: the origin's item, or its name.
    pub carry: String,
    /// The role slug of the first hop, or of the route when the hop has none.
    pub first_role: String,
    /// Role slugs judged for the route, primary first; empty when not judged.
    pub roles: Vec<String>,
    /// The names of any `Other` roles, in order.
    pub other_roles: Vec<String>,
    /// Traced on the map when a module on it is ticked: judged wires, full
    /// injection or adapted injection, and crossing at least one module
    /// boundary. Otherwise described in the panel only.
    pub injection: bool,
    /// The uses the route explains, one for each site that follows it.
    pub use_sites: Vec<String>,
    pub hops: Vec<HopView>,
    pub end: EndView,
    /// The index of the route's review in `View::route_reviews`.
    pub review: usize,
    pub update: Option<ConnectionUpdate>,
}

#[derive(Debug, Serialize)]
pub struct PointView {
    /// The project module, when the point lies inside the project.
    pub module: Option<String>,
    pub label: String,
}

#[derive(Debug, Serialize)]
pub struct HopView {
    pub to: PointView,
    /// Every fact behind the step, one for each use site that takes it.
    pub evidence: Vec<String>,
    /// "established", "possible" or "proposed".
    pub support: &'static str,
    /// Present only for a possible hop with a stated condition.
    pub condition: Option<String>,
    pub role: Option<String>,
    /// How the hop joins its modules, so the page can tell each step's role
    /// as `map-builder` does: "receiver_uses_sender", "sender_uses_receiver",
    /// "same_module" or "from_outside". None for a hop out of the project.
    pub link: Option<&'static str>,
    /// Whether the hop moves the value into a method's receiver: a call the
    /// receiving module's code makes on the value, not a hand-off. Such a
    /// step takes no moving role, as in `map-builder`.
    pub receiver: bool,
}

#[derive(Debug, Serialize)]
pub struct EndView {
    pub reached: bool,
    /// Where each use stopped; empty when the route reached its use.
    pub at: Vec<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct ReviewView {
    /// "judged", "deferred", "set_aside" (routes and dependencies) or "unreviewed".
    pub status: &'static str,
    pub reason: Option<String>,
    pub primary: Option<String>,
    pub supporting: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Evidence {
    /// "source", or "proposal" for an author's reasoning.
    pub kind: &'static str,
    pub summary: String,
    pub unit: Option<String>,
    pub location: Option<LocationView>,
}

#[derive(Debug, Serialize)]
pub struct LocationView {
    pub file: String,
    pub start: usize,
    pub end: usize,
}

pub fn view(map: &ProjectMap) -> View {
    let programs = program_modules(map);
    let crates: Vec<Crate> = map
        .modules
        .iter()
        .map(|(key, module)| crate_view(map, key, module, programs.contains(key)))
        .collect();
    let mut layers: Vec<String> = map.layers.iter().map(|layer| layer.0.clone()).collect();
    if crates.iter().any(|c| c.layer == UNASSIGNED_LAYER) {
        layers.push(UNASSIGNED_LAYER.into());
    }
    let mut direct: BTreeMap<&DependencyId, Vec<String>> = BTreeMap::new();
    for (id, route) in &map.routes {
        if route.hops.len() == 1
            && let Some(dependency) = route.hop_dependency(0)
            && let Some((key, _)) = map.dependencies.get_key_value(&dependency)
        {
            direct.entry(key).or_default().push(id.0.clone());
        }
    }
    let current_wiring = wiring_directions(&map.routes, Show::Current);
    let planned_wiring = wiring_directions(&map.routes, Show::Planned);
    let changes_wiring = wiring_directions(&map.routes, Show::Changes);
    let edges: Vec<Edge> = map
        .dependencies
        .iter()
        .map(|(id, dependency)| {
            let (from, to) = (id.from.0.as_str(), id.to.0.as_str());
            let roles =
                judged_roles(&dependency.description).unwrap_or_else(|| vec!["unreviewed".into()]);
            let current_dir = current_wiring.get(id).copied().unwrap_or_default();
            let planned_dir = planned_wiring.get(id).copied().unwrap_or_default();
            let changes_dir = changes_wiring.get(id).copied().unwrap_or_default();
            let current_arrows = arrows_with_wiring(from, to, &roles, current_dir);
            let (edge_arrows, update, arrows_by_view) = match &dependency.status {
                Status::ProposedUpdate { proposed } => {
                    let mut update = connection_update(&dependency.description, proposed, false);
                    let planned_arrows = arrows_with_wiring(from, to, &update.roles, planned_dir);
                    let changes_arrows = arrows_with_wiring(from, to, &update.roles, changes_dir);
                    let by_view = (changes_arrows != planned_arrows).then(|| ArrowsByView {
                        current: current_arrows.clone(),
                        planned: planned_arrows.clone(),
                        changes: changes_arrows,
                    });
                    update.arrows = planned_arrows;
                    (current_arrows, Some(update), by_view)
                }
                Status::ProposedAddition => {
                    let planned_arrows = arrows_with_wiring(from, to, &roles, planned_dir);
                    let changes_arrows = arrows_with_wiring(from, to, &roles, changes_dir);
                    let by_view = (changes_arrows != planned_arrows).then(|| ArrowsByView {
                        current: current_arrows,
                        planned: planned_arrows.clone(),
                        changes: changes_arrows,
                    });
                    (planned_arrows, None, by_view)
                }
                Status::Observed | Status::ProposedRemoval => {
                    let planned_arrows = arrows_with_wiring(from, to, &roles, planned_dir);
                    let changes_arrows = arrows_with_wiring(from, to, &roles, changes_dir);
                    let by_view = (planned_arrows != current_arrows
                        || changes_arrows != current_arrows)
                        .then(|| ArrowsByView {
                            current: current_arrows.clone(),
                            planned: planned_arrows,
                            changes: changes_arrows,
                        });
                    (current_arrows, None, by_view)
                }
            };
            Edge {
                status: status_slug(&dependency.status),
                from: from.into(),
                to: to.into(),
                arrows: edge_arrows,
                arrows_by_view,
                roles,
                other_roles: other_roles(&dependency.description),
                detail: review_reason(&dependency.description),
                evidence: dependency.evidence.iter().map(citation).collect(),
                routes: direct.remove(id).unwrap_or_default(),
                review: connection_review_view(&dependency.description),
                update,
            }
        })
        .collect();
    let mut route_reviews = ReviewTable::default();
    let routes: Vec<Route> = map
        .routes
        .iter()
        .map(|(id, route)| route_view(id, route, &mut route_reviews))
        .collect();
    let route_reviews = route_reviews.reviews;
    View {
        route_counts: RouteCountsByView {
            current: route_counts(&routes, &route_reviews, Show::Current),
            planned: route_counts(&routes, &route_reviews, Show::Planned),
            changes: route_counts(&routes, &route_reviews, Show::Changes),
        },
        meta: Meta {
            project: map.project.clone(),
            source: map.source.as_ref().map(|source| SourceMeta {
                graph_id: source.graph_id.0.clone(),
                revision: source.source_revision.0.clone(),
                target: source.target.clone(),
                configuration: source.configuration.clone(),
            }),
        },
        layers,
        repositories: repositories(map),
        groups: Groups {
            current: groups(&crates, &edges, Show::Current),
            planned: groups(&crates, &edges, Show::Planned),
            changes: groups(&crates, &edges, Show::Changes),
        },
        crates,
        edges,
        routes,
        route_reviews,
        evidence: map
            .evidence
            .iter()
            .map(|(id, e)| (citation(id), evidence_view(e)))
            .collect(),
        gaps: map.coverage_gaps.iter().map(evidence_view).collect(),
        warnings: vec![],
    }
}

/// Distinct repositories shown on the map when any module belongs to another
/// repository than `map.project`. Empty when every module belongs to the map's
/// own project.
fn repositories(map: &ProjectMap) -> Vec<String> {
    let mut others = BTreeSet::new();
    let mut has_own = false;
    for module in map.modules.values() {
        match &module.repository {
            Some(repo) if repo != &map.project => {
                others.insert(repo.clone());
            }
            Some(_) | None => has_own = true,
        }
    }
    if others.is_empty() {
        return Vec::new();
    }
    let mut list = Vec::new();
    if has_own {
        list.push(map.project.clone());
    }
    list.extend(others);
    list
}

/// A module's kind slug, layer and concern as a review judges them.
fn module_facets(map: &ProjectMap, review: &Review<ModuleDescription>) -> (String, String, String) {
    match review {
        Review::Judged { judgment, .. } => (
            kind_slug(&judgment.kind).to_string(),
            judgment
                .layer
                .as_ref()
                .filter(|layer| map.layers.contains(layer))
                .map_or_else(|| UNASSIGNED_LAYER.into(), |layer| layer.0.clone()),
            judgment.concern.clone(),
        ),
        _ => ("unreviewed".into(), UNASSIGNED_LAYER.into(), String::new()),
    }
}

/// The modules that are programs (mapped binary targets), from what the map
/// already records in its source target and build units.
///
/// - When `source.target` selects a single explicit Cargo target
///   (`package/kind:name`), `package` is a program only when `kind` is `bin`.
///   An explicit `lib`, `test`, `example` or `bench` target is not a program
///   even if rustc compiled an example as an executable unit.
/// - Otherwise, an in-code module is a program only when the map's evidence
///   or coverage gaps hold a non-test binary build unit
///   (`{module}/bin:{name}`) for it. Missing build-unit evidence is treated
///   as unknown rather than inferred from a bare package name in
///   `source.target`.
fn program_modules(map: &ProjectMap) -> BTreeSet<ModuleId> {
    let mut programs = BTreeSet::new();
    let in_code = |id: &ModuleId| {
        map.modules
            .get(id)
            .is_some_and(|module| module.status.in_code())
    };

    if let Some(source) = &map.source
        && !source.target.contains(',')
        && let Some((package, target_kind)) = source.target.split_once('/')
    {
        if let Some(name) = target_kind.strip_prefix("bin:")
            && !name.is_empty()
            && !name.contains('/')
        {
            let id = ModuleId(package.to_string());
            if in_code(&id) {
                programs.insert(id);
            }
        }
        return programs;
    }

    for entry in map.evidence.values().chain(&map.coverage_gaps) {
        let Some(unit) = &entry.build_unit else {
            continue;
        };
        let Some((package, rest)) = unit.0.split_once('/') else {
            continue;
        };
        let id = ModuleId(package.to_string());
        if !in_code(&id) {
            continue;
        }
        if let Some(name) = rest.strip_prefix("bin:")
            && !name.is_empty()
            && !name.contains('/')
        {
            programs.insert(id);
        }
    }

    programs
}

fn crate_view(
    map: &ProjectMap,
    key: &ModuleId,
    module: &project_map::MapModule,
    program: bool,
) -> Crate {
    let (kind, layer, concern) = module_facets(map, &module.description);
    let update = match &module.status {
        Status::ProposedUpdate { proposed } => {
            let (new_kind, new_layer, new_concern) = module_facets(map, proposed);
            let changes = [
                ("kind", &kind, &new_kind),
                ("layer", &layer, &new_layer),
                ("concern", &concern, &new_concern),
            ]
            .into_iter()
            .filter(|(_, before, after)| before != after)
            .map(|(field, before, after)| Change {
                field,
                before: before.clone(),
                after: after.clone(),
            })
            .chain(state_change(&module.description, proposed))
            .collect();
            Some(CrateUpdate {
                kind: new_kind,
                layer: new_layer,
                concern: new_concern,
                review: review_view(proposed),
                changes,
            })
        }
        _ => None,
    };
    Crate {
        name: key.0.clone(),
        status: status_slug(&module.status),
        repository: module
            .repository
            .as_ref()
            .filter(|repo| *repo != &map.project)
            .cloned(),
        program,
        kind,
        layer,
        concern,
        surface: module
            .surface
            .iter()
            .map(|item| SurfaceItem {
                name: item.name.clone(),
                kind: item_kind_slug(&item.kind),
                signature: item.signature.clone(),
                location: item.declaration.as_ref().map(location_view),
                used_by: item.used_by.iter().map(|user| user.0.clone()).collect(),
            })
            .collect(),
        review: review_view(&module.description),
        update,
    }
}

/// A connection's update. `injection`: whether a route is drawn as an
/// injection after the update; always false for a dependency.
fn connection_update(
    before: &Review<RouteDescription>,
    after: &Review<RouteDescription>,
    injection: bool,
) -> ConnectionUpdate {
    let words = |review: &Review<RouteDescription>| match review {
        Review::Judged { judgment, .. } => std::iter::once(&judgment.role)
            .chain(&judgment.other_roles)
            .map(role_words)
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    };
    let (old, new) = (words(before), words(after));
    let changes = (old != new)
        .then_some(Change {
            field: "roles",
            before: old,
            after: new,
        })
        .into_iter()
        .chain(state_change(before, after))
        .collect();
    ConnectionUpdate {
        roles: judged_roles(after).unwrap_or_else(|| vec!["unreviewed".into()]),
        other_roles: other_roles(after),
        detail: review_reason(after),
        arrows: vec![],
        injection,
        review: connection_review_view(after),
        changes,
    }
}

/// The change of review state, such as judged to deferred, if any.
fn state_change<T>(before: &Review<T>, after: &Review<T>) -> Option<Change> {
    let (before, after) = (review_view(before).status, review_view(after).status);
    (before != after).then(|| Change {
        field: "review",
        before: before.into(),
        after: after.into(),
    })
}

/// The page's views, as the browser script names them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    /// What is in code: no additions, and updates as found in code.
    Current,
    /// The code after the proposals: no removals, and updates as proposed.
    Planned,
    /// Everything, with updates as proposed.
    Changes,
}

impl Show {
    fn shows(self, status: &str) -> bool {
        match self {
            Show::Current => status != "addition",
            Show::Planned => status != "removal",
            Show::Changes => true,
        }
    }
}

/// A contract groups the implementations in its own layer that implement it,
/// as `show` draws them. Each implementation joins at most one group, and a
/// group head is never a partner.
fn groups(crates: &[Crate], edges: &[Edge], show: Show) -> BTreeMap<String, Vec<String>> {
    // A module's kind and layer, and an edge's roles, as the view shows them.
    let facets = |c: &'_ Crate| match (&c.update, show) {
        (Some(update), Show::Planned | Show::Changes) => {
            (update.kind.clone(), update.layer.clone())
        }
        _ => (c.kind.clone(), c.layer.clone()),
    };
    let roles = |e: &'_ Edge| match (&e.update, show) {
        (Some(update), Show::Planned | Show::Changes) => update.roles.clone(),
        _ => e.roles.clone(),
    };
    let by_name: BTreeMap<&str, (String, String)> = crates
        .iter()
        .filter(|c| show.shows(c.status))
        .map(|c| (c.name.as_str(), facets(c)))
        .collect();
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut placed: Vec<&str> = vec![];
    for edge in edges
        .iter()
        .filter(|e| show.shows(e.status) && roles(e).iter().any(|r| r == "implements"))
    {
        let (Some((head_kind, head_layer)), Some((_, partner_layer))) = (
            by_name.get(edge.to.as_str()),
            by_name.get(edge.from.as_str()),
        ) else {
            continue;
        };
        if head_kind != kind_slug(&ModuleKind::Contract)
            || head_layer != partner_layer
            || placed.contains(&edge.from.as_str())
        {
            continue;
        }
        placed.push(&edge.from);
        groups
            .entry(edge.to.clone())
            .or_default()
            .push(edge.from.clone());
    }
    groups.retain(|head, _| !placed.contains(&head.as_str()));
    for partners in groups.values_mut() {
        partners.sort();
    }
    groups
}

/// The distinct reviews of the routes, each once, in the order first met.
#[derive(Default)]
struct ReviewTable {
    reviews: Vec<ReviewView>,
    index: HashMap<ReviewView, usize>,
}

impl ReviewTable {
    /// The index of `review`, added if it is new.
    fn index_of(&mut self, review: ReviewView) -> usize {
        if let Some(index) = self.index.get(&review) {
            return *index;
        }
        let index = self.reviews.len();
        self.reviews.push(review.clone());
        self.index.insert(review, index);
        index
    }
}

fn route_view(id: &RouteId, route: &project_map::MapRoute, reviews: &mut ReviewTable) -> Route {
    let mut modules: Vec<String> = vec![];
    let points =
        std::iter::once(route.origin.module()).chain(route.hops.iter().map(|hop| hop.to.module()));
    for module in points {
        if let Some(module) = module
            && modules.last() != Some(&module.0)
        {
            modules.push(module.0.clone());
        }
    }
    let roles = judged_roles(&route.description).unwrap_or_default();
    // Traced when judged wires or an injection and crossing from one module
    // into another: an implementation carried by an adapter starts a route
    // of its own at the adapter, so the step that wires the original
    // implementation in can be a route of two modules.
    let injects = |review: &Review<RouteDescription>| {
        matches!(
            review,
            Review::Judged { judgment, .. }
                if std::iter::once(&judgment.role).chain(&judgment.other_roles).any(|role| matches!(
                    role,
                    UseRole::Wires | UseRole::FullInjection | UseRole::AdaptedInjection
                ))
        ) && modules.len() >= 2
    };
    let injection = injects(&route.description);
    let update = match &route.status {
        Status::ProposedUpdate { proposed } => Some(connection_update(
            &route.description,
            proposed,
            injects(proposed),
        )),
        _ => None,
    };
    let first_role = route
        .hops
        .first()
        .and_then(|hop| hop.role.as_ref())
        .map(|role| role_slug(role).to_string())
        .or_else(|| roles.first().cloned())
        .unwrap_or_else(|| "unreviewed".into());
    let origin = point_view(&route.origin);
    let carry = match &route.origin {
        RoutePoint::Project(ProjectPoint {
            item: Some(item), ..
        }) => item.clone(),
        _ => origin.label.clone(),
    };
    Route {
        id: id.0.clone(),
        status: status_slug(&route.status),
        modules,
        origin,
        carry,
        first_role,
        roles,
        other_roles: other_roles(&route.description),
        injection,
        use_sites: route.use_sites.iter().map(citation).collect(),
        hops: route
            .hops
            .iter()
            .map(|hop| {
                let (support, condition) = match &hop.support {
                    HopSupport::Established => ("established", None),
                    HopSupport::Possible { condition } => ("possible", condition.clone()),
                    HopSupport::Proposed => ("proposed", None),
                };
                HopView {
                    to: point_view(&hop.to.point()),
                    evidence: hop.evidence.iter().map(citation).collect(),
                    support,
                    condition,
                    role: hop.role.as_ref().map(|role| role_slug(role).to_string()),
                    link: match &hop.to {
                        HopTarget::Project { link, .. } => Some(link_slug(link)),
                        HopTarget::Outside(_) => None,
                    },
                    receiver: is_receiver(&hop.to),
                }
            })
            .collect(),
        end: match &route.end {
            MapRouteEnd::ReachedUse => EndView {
                reached: true,
                at: Vec::new(),
                reason: None,
            },
            MapRouteEnd::Stopped { at, reason } => EndView {
                reached: false,
                at: at.iter().map(citation).collect(),
                reason: Some(reason.clone()),
            },
        },
        review: reviews.index_of(connection_review_view(&route.description)),
        update,
    }
}

fn point_view(point: &RoutePoint) -> PointView {
    match point {
        RoutePoint::Project(ProjectPoint { module, item }) => PointView {
            module: Some(module.0.clone()),
            label: match item {
                Some(item) => format!("{} · {item}", module.0),
                None => module.0.clone(),
            },
        },
        RoutePoint::Outside(OutsidePoint::External(name)) => PointView {
            module: None,
            label: format!("{name} (external)"),
        },
        RoutePoint::Outside(OutsidePoint::Unresolved(name)) => PointView {
            module: None,
            label: format!("{name} (unresolved)"),
        },
    }
}

fn judged_roles(review: &Review<project_map::RouteDescription>) -> Option<Vec<String>> {
    match review {
        Review::Judged { judgment, .. } => Some(
            std::iter::once(&judgment.role)
                .chain(&judgment.other_roles)
                .map(|role| role_slug(role).to_string())
                .collect(),
        ),
        _ => None,
    }
}

fn other_roles(review: &Review<project_map::RouteDescription>) -> Vec<String> {
    match review {
        Review::Judged { judgment, .. } => std::iter::once(&judgment.role)
            .chain(&judgment.other_roles)
            .filter_map(|role| match role {
                UseRole::Other(name) => Some(name.clone()),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

fn review_reason<T>(review: &Review<T>) -> String {
    match review {
        Review::Judged { reason, .. } | Review::Deferred { reason } => reason.clone(),
        Review::Unreviewed => String::new(),
    }
}

/// The review of a route or dependency. Either is deferred only when set
/// aside: a route the evaluator set aside, or a dependency whose routes all
/// were. The page shows and counts both as set aside, not as awaiting review.
fn connection_review_view(review: &Review<RouteDescription>) -> ReviewView {
    let mut view = review_view(review);
    if view.status == "deferred" {
        view.status = "set_aside";
    }
    view
}

fn review_view<T>(review: &Review<T>) -> ReviewView {
    match review {
        Review::Unreviewed => ReviewView {
            status: "unreviewed",
            reason: None,
            primary: None,
            supporting: vec![],
        },
        Review::Deferred { reason } => ReviewView {
            status: "deferred",
            reason: Some(reason.clone()),
            primary: None,
            supporting: vec![],
        },
        Review::Judged {
            reason,
            primary,
            supporting,
            ..
        } => ReviewView {
            status: "judged",
            reason: Some(reason.clone()),
            primary: Some(citation(primary)),
            supporting: supporting.iter().map(citation).collect(),
        },
    }
}

fn evidence_view(evidence: &MapEvidence) -> Evidence {
    Evidence {
        kind: match evidence.kind {
            EvidenceKind::Source => "source",
            EvidenceKind::Proposal => "proposal",
        },
        summary: evidence.summary.clone(),
        unit: evidence.build_unit.as_ref().map(|unit| unit.0.clone()),
        location: evidence.location.as_ref().map(location_view),
    }
}

fn location_view(location: &Location) -> LocationView {
    LocationView {
        file: location.file.0.clone(),
        start: location.bytes.start,
        end: location.bytes.end,
    }
}

fn citation(id: &CitationId) -> String {
    id.0.clone()
}

fn status_slug<D>(status: &Status<D>) -> &'static str {
    match status {
        Status::Observed => "observed",
        Status::ProposedAddition => "addition",
        Status::ProposedUpdate { .. } => "update",
        Status::ProposedRemoval => "removal",
    }
}

/// Which way(s) a `wires` role moves along a dependency `from -> to`, from
/// the `wires` hops of the routes that travel along it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WiringDirection {
    /// A `wires` step moves `to -> from` (`HopLink::ReceiverUsesSender`).
    to_from: bool,
    /// A `wires` step moves `from -> to` (`HopLink::SenderUsesReceiver`).
    from_to: bool,
}

/// For each dependency with a `wires` route step visible in `show`, records
/// which way the wired implementation is handed along it, using each hop's
/// link and the same step rule as `map-builder`'s `route_roles` and
/// `traces.js`. Explicit moving hop roles apply even when the route itself is
/// unreviewed or deferred.
fn wiring_directions(
    routes: &BTreeMap<RouteId, project_map::MapRoute>,
    show: Show,
) -> BTreeMap<DependencyId, WiringDirection> {
    let mut directions: BTreeMap<DependencyId, WiringDirection> = BTreeMap::new();
    for route in routes.values() {
        let description = match (&route.status, show) {
            (Status::ProposedAddition, Show::Current)
            | (Status::ProposedRemoval, Show::Planned) => continue,
            (Status::ProposedUpdate { proposed }, Show::Planned | Show::Changes) => proposed,
            _ => &route.description,
        };
        let route_role = match description {
            Review::Judged { judgment, .. } => std::iter::once(&judgment.role)
                .chain(&judgment.other_roles)
                .find(|role| is_moving_use_role(role)),
            Review::Unreviewed | Review::Deferred { .. } => None,
        };
        let mut first = true;
        for (index, hop) in route.hops.iter().enumerate() {
            let Some(dependency) = route.hop_dependency(index) else {
                continue;
            };
            let HopTarget::Project { link, .. } = &hop.to else {
                continue;
            };
            let step = match (&hop.role, route_role) {
                _ if is_receiver(&hop.to) => None,
                (Some(own), _) if is_moving_use_role(own) => Some(own),
                // Only the step's wiring matters here. As in map-builder, an
                // adapted injection's unmarked first step is wires like any
                // injection's; only a hop marked adapted adapts.
                (_, Some(r)) => match (r, link) {
                    (
                        UseRole::Wires | UseRole::FullInjection | UseRole::AdaptedInjection,
                        HopLink::ReceiverUsesSender | HopLink::SenderUsesReceiver,
                    ) if first => Some(&UseRole::Wires),
                    _ => None,
                },
                _ => None,
            };
            first = false;
            if step == Some(&UseRole::Wires) {
                let entry = directions.entry(dependency).or_default();
                match link {
                    HopLink::ReceiverUsesSender => entry.to_from = true,
                    HopLink::SenderUsesReceiver => entry.from_to = true,
                    HopLink::SameModule | HopLink::FromOutside => {}
                }
            }
        }
    }
    directions
}

/// Whether a hop moves the value into a method's receiver. `map-builder`
/// labels a place `<item>.<projection>`, and both graphers name a method's
/// receiver `self`.
fn is_receiver(to: &HopTarget) -> bool {
    matches!(to, HopTarget::Project { point, .. }
        if point.item.as_deref().is_some_and(|item| item.ends_with(".self")))
}

fn is_moving_use_role(role: &UseRole) -> bool {
    matches!(
        role,
        UseRole::Wires
            | UseRole::FullInjection
            | UseRole::AdaptedInjection
            | UseRole::SuppliesInput
    )
}

/// The arrows for a dependency from `from` to `to` with these role slugs.
/// The dependency runs from the module whose code uses the other.
///
/// Roles that say the user takes something from the module it uses (direct
/// use, implements, incidental, other and unreviewed) share one arrow, drawn
/// from the used module to its user. They read the same way, so their
/// strokes run side by side under one head.
///
/// Roles that say an implementation or value moves from one module to
/// another (wires, full-injection, adapted-injection and supplies-input)
/// each get an arrow of their own, drawn the way it moves. Wires runs from
/// the implementer to the module that receives the implementation: `to` to
/// `from` when the receiver uses the implementer, or `from` to `to` when the
/// implementer hands its own implementation to a receiver it calls. Without
/// route evidence, this helper defaults to `to` to `from`. The other moving
/// roles run from the module that passes the implementation or value to the
/// module that receives it (`from` to `to`). Each is a separate claim about
/// where something goes, and a traced route lights them one at a time, so
/// none shares a head with another role.
#[cfg(test)]
pub fn arrows(from: &str, to: &str, roles: &[String]) -> Vec<Arrow> {
    arrows_with_wiring(from, to, roles, WiringDirection::default())
}

fn arrows_with_wiring(
    from: &str,
    to: &str,
    roles: &[String],
    wiring: WiringDirection,
) -> Vec<Arrow> {
    let moves = |role: &String| MOVING_ROLES.contains(&role.as_str());
    let uses: Vec<String> = roles.iter().filter(|r| !moves(r)).cloned().collect();
    let mut arrows = vec![];
    if !uses.is_empty() {
        arrows.push(Arrow {
            roles: uses,
            tail: to.into(),
            head: from.into(),
        });
    }
    for role in roles.iter().filter(|r| moves(r)) {
        if role == "wires" {
            if wiring.to_from || !wiring.from_to {
                arrows.push(Arrow {
                    roles: vec![role.clone()],
                    tail: to.into(),
                    head: from.into(),
                });
            }
            if wiring.from_to {
                arrows.push(Arrow {
                    roles: vec![role.clone()],
                    tail: from.into(),
                    head: to.into(),
                });
            }
        } else {
            arrows.push(Arrow {
                roles: vec![role.clone()],
                tail: from.into(),
                head: to.into(),
            });
        }
    }
    arrows
}

/// The slugs of the roles in which an implementation or value moves from one
/// module to another.
const MOVING_ROLES: [&str; 4] = ["wires", "injects", "adapts", "supplies"];

/// A role in words, as the panel names it.
fn role_words(role: &UseRole) -> String {
    match role {
        UseRole::DirectUse => "direct use".into(),
        UseRole::Implements => "implements".into(),
        UseRole::Wires => "wires".into(),
        UseRole::SuppliesInput => "supplies input".into(),
        UseRole::FullInjection => "full injection".into(),
        UseRole::AdaptedInjection => "adapted injection".into(),
        UseRole::Incidental => "incidental use".into(),
        UseRole::Other(name) => format!("other: {name}"),
    }
}

fn item_kind_slug(kind: &ItemKind) -> &'static str {
    match kind {
        ItemKind::Type => "type",
        ItemKind::Value => "value",
        ItemKind::Function => "function",
        ItemKind::Method => "method",
        ItemKind::Module => "module",
    }
}

fn kind_slug(kind: &ModuleKind) -> &'static str {
    match kind {
        ModuleKind::Logic => "logic",
        ModuleKind::Effect => "effect",
        ModuleKind::Composition => "composition",
        ModuleKind::Contract => "contract",
    }
}

/// The slugs the browser script draws. `Other` keeps its text in the detail.
fn link_slug(link: &HopLink) -> &'static str {
    match link {
        HopLink::ReceiverUsesSender => "receiver_uses_sender",
        HopLink::SenderUsesReceiver => "sender_uses_receiver",
        HopLink::SameModule => "same_module",
        HopLink::FromOutside => "from_outside",
    }
}

fn role_slug(role: &UseRole) -> &'static str {
    match role {
        UseRole::DirectUse => "uses",
        UseRole::Implements => "implements",
        UseRole::Wires => "wires",
        UseRole::SuppliesInput => "supplies",
        UseRole::FullInjection => "injects",
        UseRole::AdaptedInjection => "adapts",
        UseRole::Incidental => "incidental",
        UseRole::Other(_) => "other",
    }
}

#[cfg(test)]
mod tests;
