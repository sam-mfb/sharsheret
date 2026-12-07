//! Every call in the crate's function bodies, with how its target is chosen.

use crate::spans::{def, span};
use facts_rust_records as r;
use rustc_middle::ty::{TyCtxt, TypeVisitableExt};
use rustc_public::{
    CrateDef, ItemKind,
    mir::{
        Operand, TerminatorKind,
        mono::{Instance, InstanceKind},
    },
    rustc_internal::{internal, run},
    ty::{RigidTy, TyKind},
};

pub fn collect(tcx: TyCtxt<'_>) -> Vec<r::Record> {
    let collected = run(tcx, || {
        let mut records = Vec::new();
        for item in rustc_public::all_local_items() {
            let id = internal(tcx, item.def_id());
            let owner = def(tcx, tcx.typeck_root_def_id(id));
            let Some(body) = item.body() else {
                if item.kind() == ItemKind::Fn {
                    records.push(r::Record::Gap(r::GapRecord {
                        span: span(tcx, tcx.def_span(id)),
                        reason: format!("no body available for {}", tcx.def_path_str(id)),
                    }));
                }
                continue;
            };
            for block in &body.blocks {
                let TerminatorKind::Call { func, .. } = &block.terminator.kind else {
                    continue;
                };
                let Some(at) = span(tcx, internal(tcx, block.terminator.span)) else {
                    continue;
                };
                let (callee, dispatch) = callee(tcx, func, body.locals());
                records.push(r::Record::Call(r::CallRecord {
                    owner: owner.clone(),
                    callee: callee.map(|c| def(tcx, c)),
                    dispatch,
                    span: at,
                }));
            }
        }
        records
    });
    match collected {
        Ok(records) => records,
        Err(error) => vec![r::Record::Gap(r::GapRecord {
            span: None,
            reason: format!("function bodies could not be read: {error:?}"),
        })],
    }
}

fn callee(
    tcx: TyCtxt<'_>,
    func: &Operand,
    locals: &[rustc_public::mir::LocalDecl],
) -> (Option<rustc_span::def_id::DefId>, r::Dispatch) {
    let Ok(TyKind::RigidTy(RigidTy::FnDef(callee, args))) = func.ty(locals).map(|t| t.kind())
    else {
        return (None, r::Dispatch::Indirect);
    };
    let declared = internal(tcx, callee.def_id());
    if tcx.is_foreign_item(declared) {
        return (Some(declared), r::Dispatch::Foreign);
    }
    if tcx.trait_of_assoc(declared).is_none() {
        return (Some(declared), r::Dispatch::Direct);
    }
    // A trait method on a type that is still a parameter here.
    if internal(tcx, &args).has_param() {
        return (Some(declared), r::Dispatch::Contract);
    }
    match Instance::resolve(callee, &args) {
        Ok(instance) if instance.kind == InstanceKind::Item => (
            Some(internal(tcx, instance.def.def_id())),
            r::Dispatch::SelectedImplementation,
        ),
        Ok(instance) if matches!(instance.kind, InstanceKind::Virtual { .. }) => {
            (Some(declared), r::Dispatch::Contract)
        }
        // A compiler-generated implementation, such as a closure's call
        // operator or a derived method.
        Ok(_) => (Some(declared), r::Dispatch::SelectedImplementation),
        Err(_) => (Some(declared), r::Dispatch::Contract),
    }
}
