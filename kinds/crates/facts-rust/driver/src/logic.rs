//! Where a body does more than wire.
//!
//! Wiring is calling functions and methods, building structs, enums,
//! tuples and arrays, binding names with `let`, reading fields, taking and
//! following references, writing literals and paths, returning, and
//! closures that do only these. Everything else is logic: `if`, `match`,
//! loops, `let ... else`, operators, indexing, assignment and casts.
//!
//! `?` and `.await` are not logic. Code a macro writes is not counted; code
//! the macro was given is. A `for` or `while` loop is one place of logic,
//! not the branches Rust writes for it.

use rustc_hir::{
    self as hir, Expr, ExprKind, LoopSource, MatchSource, UnOp,
    intravisit::{self, Visitor},
};
use rustc_middle::ty::TyCtxt;
use rustc_span::{ExpnKind, Span};

/// The places of logic in a body, in source order.
pub fn sites<'tcx>(tcx: TyCtxt<'tcx>, body: &'tcx hir::Body<'tcx>) -> Vec<Span> {
    let mut finder = Finder {
        tcx,
        found: Vec::new(),
    };
    finder.visit_expr(body.value);
    finder.found.sort_by_key(|s| (s.lo(), s.hi()));
    finder.found.dedup();
    finder.found
}

struct Finder<'tcx> {
    tcx: TyCtxt<'tcx>,
    found: Vec<Span>,
}

/// Whether a macro wrote the code at `span`, as opposed to the code it was
/// given or one of Rust's own rewrites.
fn by_macro(span: Span) -> bool {
    matches!(span.ctxt().outer_expn_data().kind, ExpnKind::Macro(..))
}

impl<'tcx> Visitor<'tcx> for Finder<'tcx> {
    fn visit_expr(&mut self, e: &'tcx Expr<'tcx>) {
        if by_macro(e.span) {
            intravisit::walk_expr(self, e);
            return;
        }
        match e.kind {
            ExprKind::Call(..)
            | ExprKind::MethodCall(..)
            | ExprKind::Struct(..)
            | ExprKind::Tup(..)
            | ExprKind::Array(..)
            | ExprKind::Repeat(..)
            | ExprKind::Lit(..)
            | ExprKind::Path(..)
            | ExprKind::AddrOf(..)
            | ExprKind::Field(..)
            | ExprKind::Unary(UnOp::Deref, _)
            | ExprKind::Block(..)
            | ExprKind::Ret(..)
            | ExprKind::DropTemps(..)
            | ExprKind::Type(..)
            // Part of an `if let` or `while let`, which is counted.
            | ExprKind::Let(..) => intravisit::walk_expr(self, e),
            // A negative number.
            ExprKind::Unary(UnOp::Neg, inner) if matches!(inner.kind, ExprKind::Lit(_)) => {}
            ExprKind::Closure(closure) => {
                let body = self.tcx.hir_body(closure.body);
                self.visit_expr(body.value);
            }
            // `?` and `.await`: only what they apply to.
            ExprKind::Match(scrutinee, _, MatchSource::TryDesugar(_) | MatchSource::AwaitDesugar) => {
                self.visit_expr(scrutinee)
            }
            // Inside a `for`, which its loop counts.
            ExprKind::Match(_, _, MatchSource::ForLoopDesugar) => intravisit::walk_expr(self, e),
            ExprKind::Break(..) | ExprKind::Continue(..) if e.span.desugaring_kind().is_some() => {}
            ExprKind::Loop(block, _, LoopSource::While, _) => {
                self.found.push(e.span);
                // The loop holds `if cond { body } else { break }`.
                match block.expr.map(|e| e.kind) {
                    Some(ExprKind::If(cond, then, _)) => {
                        self.visit_expr(cond);
                        self.visit_expr(then);
                    }
                    _ => self.visit_block(block),
                }
            }
            _ => {
                self.found.push(e.span);
                intravisit::walk_expr(self, e);
            }
        }
    }

    fn visit_local(&mut self, local: &'tcx hir::LetStmt<'tcx>) {
        if local.els.is_some() && !by_macro(local.span) {
            self.found.push(local.span);
        }
        intravisit::walk_local(self, local);
    }

    // Items inside a body are bodies of their own.
    fn visit_nested_item(&mut self, _: hir::ItemId) {}
}
