//! Converting rustc's spans and items to records.

use facts_rust_records as r;
use rustc_middle::ty::{TyCtxt, print::with_no_trimmed_paths, print::with_no_visible_paths};
use rustc_span::{Span, def_id::DefId};

pub fn def(tcx: TyCtxt<'_>, id: DefId) -> r::Def {
    r::Def {
        crate_name: tcx.crate_name(id.krate).to_string(),
        path: tcx.def_path(id).to_string_no_crate_verbose(),
        // The path from the defining crate, not a re-export, and not shortened.
        name: with_no_visible_paths!(with_no_trimmed_paths!(tcx.def_path_str(id))),
    }
}

/// The span the user wrote: for macro output, the macro invocation.
pub fn span(tcx: TyCtxt<'_>, span: Span) -> Option<r::Span> {
    let span = span.source_callsite();
    if span.is_dummy() {
        return None;
    }
    let map = tcx.sess.source_map();
    let lo = map.lookup_byte_offset(span.lo());
    let hi = map.lookup_byte_offset(span.hi());
    let start = map.lookup_char_pos(span.lo());
    Some(r::Span {
        file: lo.sf.name.prefer_local_unconditionally().to_string(),
        lo: lo.pos.0 as usize,
        hi: hi.pos.0 as usize,
        line: start.line,
        column: start.col.0 + 1,
    })
}
