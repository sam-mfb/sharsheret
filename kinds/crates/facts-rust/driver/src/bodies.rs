//! The crate's bodies: code written by hand that runs.
//!
//! A free function, an inherent method and a trait's default method are
//! each a body. A trait impl with at least one method is one body, since
//! its methods are bound to the trait and a waiver is placed on the impl.
//! Trait methods without a default, constants, types and impls with no
//! methods are declarations. Impls that `#[derive]` writes are skipped.
//!
//! Each body comes with its places of logic; see [`crate::logic`].

use crate::logic;
use crate::spans::span;
use facts_rust_records as r;
use rustc_hir::def::DefKind;
use rustc_middle::ty::{TyCtxt, print::with_no_trimmed_paths, print::with_no_visible_paths};
use rustc_span::def_id::LocalDefId;
use rustc_span::hygiene::{ExpnKind, MacroKind};

pub fn collect(tcx: TyCtxt<'_>) -> Vec<r::Record> {
    let mut records = Vec::new();
    for id in tcx.hir_crate_items(()).definitions() {
        if !is_body(tcx, id) || derived(tcx, id) {
            continue;
        }
        if let Some(at) = span(tcx, tcx.def_span(id)) {
            let path = with_no_visible_paths!(with_no_trimmed_paths!(tcx.def_path_str(id)));
            records.push(r::Record::Body(r::BodyRecord {
                name: impl_name(&path).unwrap_or(path),
                span: at,
                logic: logic_sites(tcx, id),
            }));
        }
    }
    records
}

/// The places of logic in a body; for a trait impl, in all its methods.
fn logic_sites(tcx: TyCtxt<'_>, id: LocalDefId) -> Vec<r::Span> {
    let owners: Vec<LocalDefId> = match tcx.def_kind(id) {
        DefKind::Impl { .. } => tcx
            .associated_item_def_ids(id)
            .iter()
            .filter_map(|item| item.as_local())
            .collect(),
        _ => vec![id],
    };
    owners
        .into_iter()
        .filter_map(|owner| tcx.hir_maybe_body_owned_by(owner))
        .flat_map(|body| logic::sites(tcx, body))
        .filter_map(|site| span(tcx, site))
        .collect()
}

fn is_body(tcx: TyCtxt<'_>, id: LocalDefId) -> bool {
    match tcx.def_kind(id) {
        DefKind::Fn => true,
        DefKind::AssocFn => {
            let parent = tcx.local_parent(id);
            match tcx.def_kind(parent) {
                // Counted with its impl.
                DefKind::Impl { of_trait: true } => false,
                // Only a default method has code.
                DefKind::Trait => tcx.hir_maybe_body_owned_by(id).is_some(),
                _ => true,
            }
        }
        DefKind::Impl { of_trait: true } => tcx
            .associated_item_def_ids(id)
            .iter()
            .any(|item| tcx.def_kind(*item) == DefKind::AssocFn),
        _ => false,
    }
}

/// Whether `#[derive]` wrote the item, or the impl that holds it.
fn derived(tcx: TyCtxt<'_>, id: LocalDefId) -> bool {
    let by_derive = |id: LocalDefId| {
        matches!(
            tcx.def_span(id).ctxt().outer_expn_data().kind,
            ExpnKind::Macro(MacroKind::Derive, _)
        )
    };
    by_derive(id) || (tcx.def_kind(id) == DefKind::AssocFn && by_derive(tcx.local_parent(id)))
}

/// rustc names a trait impl `<Type as Trait>`; people write `impl Trait for Type`.
fn impl_name(path: &str) -> Option<String> {
    let inner = path.strip_prefix('<')?.strip_suffix('>')?;
    let (ty, tr) = inner.rsplit_once(" as ")?;
    Some(format!("impl {tr} for {ty}"))
}
