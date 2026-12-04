use super::*;
use crate::combine;
use project_map::example::sharsheret;
use project_map::*;
use std::collections::BTreeMap;

const NOTE: &str = "note:layers";

fn dependency_id(from: &str, to: &str) -> DependencyId {
    DependencyId {
        from: ModuleId(from.into()),
        to: ModuleId(to.into()),
    }
}

fn layer(name: &str) -> LayerName {
    LayerName(name.into())
}

fn upward(from: &str, from_layer: &str, to: &str, to_layer: &str) -> UpwardDependency {
    UpwardDependency {
        dependency: dependency_id(from, to),
        from_layer: layer(from_layer),
        to_layer: layer(to_layer),
    }
}

fn uses(status: Status<RouteDescription>, citation: &str) -> MapDependency {
    MapDependency {
        status,
        evidence: vec![CitationId(citation.into())],
        description: Review::Judged {
            judgment: RouteDescription {
                role: UseRole::DirectUse,
                other_roles: vec![],
            },
            reason: "Because.".into(),
            primary: CitationId(citation.into()),
            supporting: vec![],
        },
    }
}

/// The example map, where map-web (in Map) also uses mapper (in Program).
fn base() -> ProjectMap {
    let mut base = sharsheret();
    // Any citation of the example's in code will do.
    base.dependencies.insert(
        dependency_id("map-web", "mapper"),
        uses(Status::Observed, "dependency:mapper>map-web"),
    );
    base
}

fn draft() -> Draft {
    Draft {
        base: DraftBase::Saved("map.toml".into()),
        layers: Layers::empty(),
        modules: BTreeMap::new(),
        dependencies: BTreeMap::new(),
        routes: BTreeMap::new(),
        evidence: BTreeMap::from([(
            CitationId(NOTE.into()),
            MapEvidence {
                kind: EvidenceKind::Proposal,
                build_unit: None,
                summary: "A note.".into(),
                location: None,
            },
        )]),
        update: Updates::default(),
        remove: Removals::default(),
    }
}

fn warnings(draft: &Draft) -> LayerWarnings {
    let base = base();
    let combined = combine(draft, Some(&base)).unwrap();
    assert_eq!(combined.problems, []);
    layer_warnings(&combined.map, Some(&base))
}

#[test]
fn the_base_s_upward_dependencies_are_counted_not_listed() {
    assert_eq!(
        upward_dependencies(&base()),
        [upward("map-web", "Map", "mapper", "Program")]
    );
    assert_eq!(
        warnings(&draft()),
        LayerWarnings {
            draft: vec![],
            base: 1
        }
    );
}

#[test]
fn a_proposed_dependency_on_a_higher_layer_is_the_draft_s_warning() {
    let mut draft = draft();
    // project-graph is in Evidence, map-builder in Map, which is above it.
    draft.dependencies.insert(
        dependency_id("project-graph", "map-builder"),
        uses(Status::ProposedAddition, NOTE),
    );
    // A use of a lower layer points down, as it should.
    draft.dependencies.insert(
        dependency_id("map-builder", "project-graph-rust"),
        uses(Status::ProposedAddition, NOTE),
    );
    assert_eq!(
        warnings(&draft),
        LayerWarnings {
            draft: vec![upward("project-graph", "Evidence", "map-builder", "Map")],
            base: 1
        }
    );
}

#[test]
fn moving_a_module_down_makes_its_existing_uses_the_draft_s_warnings() {
    let mut draft = draft();
    // project-graph-rust uses project-graph, both in Evidence. Moving
    // project-graph up to Map leaves its user below it.
    draft.update.modules.insert(
        ModuleId("project-graph".into()),
        Update {
            changes: ModuleChanges {
                layer: Some(layer("Map")),
                ..ModuleChanges::default()
            },
            reason: "Because.".into(),
            primary: CitationId(NOTE.into()),
            supporting: vec![],
        },
    );
    let found = warnings(&draft);
    assert!(
        found.draft.contains(&upward(
            "project-graph-rust",
            "Evidence",
            "project-graph",
            "Map"
        )),
        "{found:?}"
    );
    assert_eq!(found.base, 1);
}

#[test]
fn a_removed_dependency_or_module_points_nowhere() {
    let mut map = base();
    map.dependencies
        .get_mut(&dependency_id("map-web", "mapper"))
        .unwrap()
        .status = Status::ProposedRemoval;
    assert_eq!(upward_dependencies(&map), []);
    let mut map = base();
    map.modules
        .get_mut(&ModuleId("mapper".into()))
        .unwrap()
        .status = Status::ProposedRemoval;
    assert_eq!(upward_dependencies(&map), []);
}

#[test]
fn a_module_in_an_unlisted_layer_is_left_out() {
    let mut map = base();
    let Review::Judged { judgment, .. } = &mut map
        .modules
        .get_mut(&ModuleId("mapper".into()))
        .unwrap()
        .description
    else {
        unreachable!("the example judges every module");
    };
    judgment.layer = Some(layer("Elsewhere"));
    assert_eq!(upward_dependencies(&map), []);
}

#[test]
fn a_draft_that_stands_alone_has_no_base_warnings() {
    let map = base();
    assert_eq!(
        layer_warnings(&map, None),
        LayerWarnings {
            draft: vec![upward("map-web", "Map", "mapper", "Program")],
            base: 0
        }
    );
}
