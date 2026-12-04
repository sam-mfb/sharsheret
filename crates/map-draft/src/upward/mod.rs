//! Dependencies that point up the layers: a module that uses a module whose
//! layer is listed above its own. The map's layers run from top to bottom,
//! so a module's layer should sit at or above every layer it uses. These are
//! warnings, as `sst eval check` gives them for clusters, not problems.

use project_map::{DependencyId, LayerName, MapModule, ModuleId, ProjectMap, Review, Status};

/// A dependency whose user sits in a layer below the layer of the module it
/// uses.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UpwardDependency {
    pub dependency: DependencyId,
    /// The user's layer.
    pub from_layer: LayerName,
    /// The used module's layer, listed above `from_layer`.
    pub to_layer: LayerName,
}

/// A draft's layer warnings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerWarnings {
    /// The dependencies that point up the layers in the combined map but not
    /// in the base: those the draft adds, or whose modules it moves.
    pub draft: Vec<UpwardDependency>,
    /// How many dependencies point up the layers in the base map.
    pub base: usize,
}

/// The layer warnings for a draft: the upward dependencies of `combined`
/// that `base` does not already have, and the number `base` has. A draft
/// that stands alone has no base.
pub fn layer_warnings(combined: &ProjectMap, base: Option<&ProjectMap>) -> LayerWarnings {
    let before = base.map(upward_dependencies).unwrap_or_default();
    let draft = upward_dependencies(combined)
        .into_iter()
        .filter(|upward| !before.contains(upward))
        .collect();
    LayerWarnings {
        draft,
        base: before.len(),
    }
}

/// Each dependency of `map`, as planned, whose user's layer is listed below
/// the used module's layer. A planned map leaves out what is proposed for
/// removal and takes a module's layer from its proposed update. Modules
/// without a judged layer the map lists are left out.
pub fn upward_dependencies(map: &ProjectMap) -> Vec<UpwardDependency> {
    let position = |module: &ModuleId| {
        let layer = map.modules.get(module).and_then(planned_layer)?;
        let at = map.layers.iter().position(|listed| listed == layer)?;
        Some((layer, at))
    };
    map.dependencies
        .iter()
        .filter(|(_, dependency)| !dependency.status.is_removal())
        .filter_map(|(id, _)| {
            let (from_layer, from_at) = position(&id.from)?;
            let (to_layer, to_at) = position(&id.to)?;
            (to_at < from_at).then(|| UpwardDependency {
                dependency: id.clone(),
                from_layer: from_layer.clone(),
                to_layer: to_layer.clone(),
            })
        })
        .collect()
}

/// A module's layer as planned, or none for a module proposed for removal.
fn planned_layer(module: &MapModule) -> Option<&LayerName> {
    let review = match &module.status {
        Status::ProposedRemoval => return None,
        Status::ProposedUpdate { proposed } => proposed,
        Status::Observed | Status::ProposedAddition => &module.description,
    };
    match review {
        Review::Judged { judgment, .. } => judgment.layer.as_ref(),
        Review::Unreviewed | Review::Deferred { .. } => None,
    }
}

#[cfg(test)]
mod tests;
