//! Line comments addressed to the checker, and the item each one covers.
//!
//! A comment covers the next item in its file (a function, method, impl,
//! trait, module, type, constant or static) when only whitespace, other
//! comments and attributes come between them. Otherwise it covers nothing.
//! A comment before `mod name;` covers the whole file the module is read
//! from. Doc comments are never addressed to the checker.

use crate::spans::span;
use facts_rust_records as r;
use rustc_hir::ItemKind;
use rustc_hir::def::DefKind;
use rustc_hir::def_id::{CRATE_DEF_ID, LOCAL_CRATE};
use rustc_lexer::{FrontmatterAllowed, TokenKind, tokenize};
use rustc_middle::ty::TyCtxt;
use rustc_span::{BytePos, Span};

/// What every comment addressed to the checker starts with, after `//`.
const PREFIX: &str = "sst-";

pub fn collect(tcx: TyCtxt<'_>) -> Vec<r::Record> {
    let map = tcx.sess.source_map();
    // Every item that a comment can cover: where it is written, and what it
    // covers. They differ only for a module, whose contents may be in a file
    // of their own.
    let items: Vec<(Span, Span)> = tcx
        .hir_crate_items(())
        .definitions()
        .filter(|id| *id != CRATE_DEF_ID)
        .filter(|id| {
            matches!(
                tcx.def_kind(*id),
                DefKind::Fn
                    | DefKind::AssocFn
                    | DefKind::Impl { .. }
                    | DefKind::Trait
                    | DefKind::Mod
                    | DefKind::Struct
                    | DefKind::Enum
                    | DefKind::Union
                    | DefKind::Const { .. }
                    | DefKind::AssocConst { .. }
                    | DefKind::Static { .. }
            )
        })
        .map(|id| {
            let whole = tcx.hir_span_with_body(tcx.local_def_id_to_hir_id(id));
            // Only a module item; methods and associated constants are not items.
            if tcx.def_kind(id) == DefKind::Mod
                && let ItemKind::Mod(_, module) = tcx.hir_expect_item(id).kind
            {
                (whole, module.spans.inner_span)
            } else {
                (whole, whole)
            }
        })
        .filter(|(written, _)| !written.from_expansion())
        .collect();

    let mut records = Vec::new();
    for file in map.files().iter() {
        if file.cnum != LOCAL_CRATE || !file.name.is_real() {
            continue;
        }
        let Some(source) = file.src.as_ref() else {
            continue;
        };
        let start = file.start_pos;
        let mut offset = 0usize;
        for token in tokenize(source, FrontmatterAllowed::No) {
            let len = token.len as usize;
            let text = &source[offset..offset + len];
            if let TokenKind::LineComment { doc_style: None } = token.kind
                && let Some(body) = text.strip_prefix("//")
                && body.trim_start().starts_with(PREFIX)
            {
                let comment = Span::with_root_ctxt(
                    start + BytePos(offset as u32),
                    start + BytePos((offset + len) as u32),
                );
                let after = offset + len;
                let covers = items
                    .iter()
                    .filter(|(written, _)| {
                        written.lo() >= comment.hi() && written.lo() < file.end_position()
                    })
                    .min_by_key(|(written, _)| (written.lo(), std::cmp::Reverse(written.hi())))
                    .filter(|(written, _)| {
                        let gap = (written.lo() - start).0 as usize;
                        only_attributes_between(&source[after..gap])
                    })
                    .and_then(|(_, covers)| span(tcx, *covers));
                if let Some(at) = span(tcx, comment) {
                    records.push(r::Record::Comment(r::CommentRecord {
                        text: body.trim().to_string(),
                        span: at,
                        covers,
                    }));
                }
            }
            offset += len;
        }
    }
    records
}

/// Whether `text` holds nothing but whitespace, comments and attributes.
fn only_attributes_between(text: &str) -> bool {
    let mut depth = 0usize;
    let mut expect_bracket = false;
    for token in tokenize(text, FrontmatterAllowed::No) {
        match token.kind {
            TokenKind::Whitespace
            | TokenKind::LineComment { .. }
            | TokenKind::BlockComment { .. } => {}
            _ if depth > 0 => match token.kind {
                TokenKind::OpenBracket => depth += 1,
                TokenKind::CloseBracket => depth -= 1,
                _ => {}
            },
            TokenKind::Pound => expect_bracket = true,
            TokenKind::Bang if expect_bracket => {}
            TokenKind::OpenBracket if expect_bracket => {
                expect_bracket = false;
                depth = 1;
            }
            _ => return false,
        }
    }
    depth == 0 && !expect_bracket
}
