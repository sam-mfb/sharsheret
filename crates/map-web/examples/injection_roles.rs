//! Writes a sample page showing how the map draws wiring and injection.
//!
//!     cargo run -p map-web --example injection_roles -- --out /path/to/map.html
//!
//! The map is written by hand. Its kkt modules follow kashkeshet:
//! `kkt-identity-keymode` implements `kkt-identity`'s contract, `kashkeshet`
//! wires it and injects it in full into `kkt-server`, which injects it in
//! full into `kkt-mcp`; `kkt-server` also uses it. The `example-` modules are
//! invented, to show one adapted injection: the SqliteStore's route ends
//! inside example-app's StoreBackend adapter, and the adapter's own route
//! carries it on, passed on by a full injection judged on that route alone.

use UseRole::*;
use project_map::*;
use std::collections::BTreeMap;
use std::process::ExitCode;

const USAGE: &str = "usage: injection_roles --out <file>";
const NOTE: &str = "note";

fn id(name: &str) -> ModuleId {
    ModuleId(name.into())
}

fn module(kind: ModuleKind, layer: &str, concern: &str) -> MapModule {
    MapModule {
        status: Status::Observed,
        name: "sample".into(),
        repository: None,
        surface: vec![],
        description: Review::Judged {
            judgment: ModuleDescription {
                concern: concern.into(),
                kind,
                layer: Some(LayerName(layer.into())),
            },
            reason: "Written by hand for this sample.".into(),
            primary: CitationId(NOTE.into()),
            supporting: vec![],
        },
    }
}

fn judged(roles: &[UseRole], reason: &str) -> Review<RouteDescription> {
    Review::Judged {
        judgment: RouteDescription {
            role: roles[0].clone(),
            other_roles: roles[1..].to_vec(),
        },
        reason: reason.into(),
        primary: CitationId(NOTE.into()),
        supporting: vec![],
    }
}

fn dependency(
    from: &str,
    to: &str,
    roles: &[UseRole],
    reason: &str,
) -> (DependencyId, MapDependency) {
    (
        DependencyId {
            from: id(from),
            to: id(to),
        },
        MapDependency {
            status: Status::Observed,
            evidence: vec![CitationId(NOTE.into())],
            description: judged(roles, reason),
        },
    )
}

fn hop(module: &str, link: HopLink, role: UseRole) -> MapHop {
    MapHop {
        to: HopTarget::Project {
            point: ProjectPoint {
                module: id(module),
                item: None,
            },
            link,
        },
        evidence: vec![CitationId(NOTE.into())],
        support: HopSupport::Established,
        role: Some(role),
    }
}

/// A route that carries `carries` from its `origin` module through `hops`,
/// each the module it reaches, how it joins the module before and its role.
/// `role` is the route's own.
fn route(
    origin: &str,
    carries: &str,
    hops: &[(&str, HopLink, UseRole)],
    role: UseRole,
    reason: &str,
) -> MapRoute {
    MapRoute {
        status: Status::Observed,
        use_sites: vec![],
        origin: RoutePoint::Project(ProjectPoint {
            module: id(origin),
            item: Some(carries.into()),
        }),
        hops: hops
            .iter()
            .map(|(module, link, role)| hop(module, link.clone(), role.clone()))
            .collect(),
        end: MapRouteEnd::ReachedUse,
        description: judged(&[role], reason),
    }
}

/// Why example-app's routes are an adapted injection. One relationship
/// draws on both: the SqliteStore's route ends inside the adapter, and the
/// adapter's own route starts there.
const ADAPTED: &str = "example-app takes a SqliteStore from example-sqlite-store and wraps it in StoreBackend, its own adapter implementing example-cache's CacheBackend. It injects the adapter into example-cache, which passes it on unchanged to example-worker. The SqliteStore's route ends inside StoreBackend; the adapter's route starts there.";

fn sample() -> ProjectMap {
    let layers = ["Program", "Servers", "Contracts"];
    ProjectMap {
        project: "injection roles sample".into(),
        source: None,
        layers: Layers::new(layers.iter().map(|l| LayerName(l.to_string())).collect())
            .expect("the layer names differ"),
        modules: BTreeMap::from([
            (
                id("kashkeshet"),
                module(
                    ModuleKind::Composition,
                    "Program",
                    "Builds the server from its configuration and runs it.",
                ),
            ),
            (
                id("kkt-server"),
                module(
                    ModuleKind::Effect,
                    "Servers",
                    "Serves the chat over HTTP and admits each caller.",
                ),
            ),
            (
                id("kkt-mcp"),
                module(
                    ModuleKind::Effect,
                    "Servers",
                    "Answers MCP requests for admitted agents.",
                ),
            ),
            (
                id("kkt-identity"),
                module(
                    ModuleKind::Contract,
                    "Contracts",
                    "Defines how a caller is identified.",
                ),
            ),
            (
                id("kkt-identity-keymode"),
                module(
                    ModuleKind::Logic,
                    "Contracts",
                    "Identifies callers by their access key.",
                ),
            ),
            (
                id("example-app"),
                module(
                    ModuleKind::Composition,
                    "Program",
                    "Invented: builds a cache backed by a SQLite store.",
                ),
            ),
            (
                id("example-cache"),
                module(
                    ModuleKind::Effect,
                    "Servers",
                    "Invented: caches values through a CacheBackend it defines.",
                ),
            ),
            (
                id("example-worker"),
                module(
                    ModuleKind::Effect,
                    "Contracts",
                    "Invented: evicts stale cache entries in the background.",
                ),
            ),
            (
                id("example-sqlite-store"),
                module(
                    ModuleKind::Effect,
                    "Contracts",
                    "Invented: stores records in SQLite behind its own Store trait.",
                ),
            ),
        ]),
        dependencies: BTreeMap::from([
            dependency(
                "kkt-identity-keymode",
                "kkt-identity",
                &[Implements],
                "KeyMode implements kkt-identity's Identify trait.",
            ),
            dependency(
                "kashkeshet",
                "kkt-identity-keymode",
                &[Wires],
                "kashkeshet constructs KeyMode from kkt-identity-keymode for the configured key mode.",
            ),
            dependency(
                "kashkeshet",
                "kkt-server",
                &[FullInjection, DirectUse],
                "kashkeshet passes the KeyMode it built into kkt-server's Parts as Arc<dyn Identify>, unchanged.\nkkt-server also uses it itself: its AdmissionGate calls Identify::operator.",
            ),
            dependency(
                "kkt-server",
                "kkt-mcp",
                &[FullInjection],
                "kkt-server hands the same Arc<dyn Identify> to kkt-mcp's handler, unchanged.",
            ),
            dependency(
                "kkt-server",
                "kkt-identity",
                &[DirectUse],
                "kkt-server holds the implementation behind kkt-identity's Identify trait.",
            ),
            dependency(
                "kkt-mcp",
                "kkt-identity",
                &[DirectUse],
                "kkt-mcp calls Identify::identify on each request.",
            ),
            dependency(
                "example-app",
                "example-sqlite-store",
                &[Wires],
                "example-app opens a SqliteStore, example-sqlite-store's implementation of its own Store trait.",
            ),
            dependency(
                "example-cache",
                "example-worker",
                &[DirectUse, FullInjection],
                "example-cache starts an Evictor from example-worker and calls Evictor::run.\nThe evaluator judged the hand-off of the adapter on route R2b alone; map-builder gives this dependency that step's full injection, so it has an arrow of its own.",
            ),
            dependency(
                "example-app",
                "example-cache",
                &[AdaptedInjection],
                "example-app wraps the SqliteStore in StoreBackend, its own adapter implementing example-cache's CacheBackend (get reads through Store::read, put writes through Store::write), and passes the adapter to Cache::new.",
            ),
        ]),
        routes: BTreeMap::from([
            (
                RouteId("R1".into()),
                route(
                    "kkt-identity-keymode",
                    "KeyMode",
                    &[
                        ("kashkeshet", HopLink::ReceiverUsesSender, Wires),
                        ("kkt-server", HopLink::SenderUsesReceiver, FullInjection),
                        ("kkt-mcp", HopLink::SenderUsesReceiver, FullInjection),
                    ],
                    FullInjection,
                    "KeyMode is built in kashkeshet and passed unchanged through kkt-server to kkt-mcp.",
                ),
            ),
            (
                RouteId("R2a".into()),
                route(
                    "example-sqlite-store",
                    "SqliteStore",
                    &[("example-app", HopLink::ReceiverUsesSender, Wires)],
                    AdaptedInjection,
                    ADAPTED,
                ),
            ),
            (
                RouteId("R2b".into()),
                route(
                    "example-app",
                    "StoreBackend",
                    &[
                        (
                            "example-cache",
                            HopLink::SenderUsesReceiver,
                            AdaptedInjection,
                        ),
                        ("example-worker", HopLink::SenderUsesReceiver, FullInjection),
                    ],
                    AdaptedInjection,
                    ADAPTED,
                ),
            ),
        ]),
        evidence: BTreeMap::from([(
            CitationId(NOTE.into()),
            MapEvidence {
                kind: EvidenceKind::Source,
                build_unit: None,
                summary: "This sample map is written by hand; it cites no source.".into(),
                location: None,
            },
        )]),
        coverage_gaps: vec![],
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [flag, out] = args.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    if flag != "--out" {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    }
    match std::fs::write(out, map_web::page(&sample())) {
        Ok(()) => {
            println!("Wrote {out}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("could not write {out}: {error}");
            ExitCode::FAILURE
        }
    }
}
