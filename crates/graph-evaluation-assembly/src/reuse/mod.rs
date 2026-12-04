//! Carrying still-valid answers from an older workbook into a fresh workbook.
//!
//! Pure logic with no file-system access: [`carry_over`] checks every old
//! answer against both workbooks so that:
//! - every cited handle (route, fact, item) still resolves AND still refers to
//!   the same evidence (modulo source line/byte shifts),
//! - every answer passes the normal checks (including the local-path rule), and
//! - copied relationships keep their original identifiers so evaluation order
//!   (and first-citer hop roles) is unchanged.

use crate::answers::{self, Answers, Edit, ModuleAnswer, Refused, RelationshipAnswer};
use crate::checking::{self, Progress, Subject};
use crate::workbook::{PieceId, PieceSubject, RefInfo, Workbook};

/// One answer from the older workbook that was not copied, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppedAnswer {
    pub subject: Subject,
    /// Every check failure that prevented this answer from being copied.
    pub reasons: Vec<String>,
}

/// The result of replaying an older workbook's answers onto a new workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedOver {
    /// Every copied answer that passed the checks against the new workbook.
    pub answers: Answers,
    /// Number of individual answers copied (cluster list, module decisions,
    /// relationships, and set-aside routes).
    pub copied: usize,
    /// Answers from the older workbook that were dropped, with reasons.
    pub dropped: Vec<DroppedAnswer>,
}

/// Copies each answer from `old_answers` whose citations still resolve to the
/// same evidence in `new_workbook` as in `old_workbook` and that passes the
/// normal checks (including `local_paths`), leaving anything stale, changed,
/// or invalid out and recording why each was dropped.
pub fn carry_over(
    old_workbook: &Workbook,
    new_workbook: &Workbook,
    old_answers: &Answers,
    local_paths: &[String],
) -> CarriedOver {
    let mut kept = Answers::new();
    let mut copied = 0;
    let mut dropped = Vec::new();

    // 1. Cluster list first so module judgments check against it.
    for (piece_id, piece) in old_answers {
        let Some(names) = &piece.clusters else {
            continue;
        };
        if *piece_id != PieceId::clusters() {
            dropped.push(DroppedAnswer {
                subject: Subject::Clusters,
                reasons: vec!["the cluster list belongs in the clusters piece".into()],
            });
            continue;
        }
        match answers::record_with_local_paths(
            new_workbook,
            &kept,
            Edit::Clusters(names.clone()),
            local_paths,
        ) {
            Ok(recorded) => {
                kept = recorded.answers;
                copied += 1;
            }
            Err(refused) => dropped.push(DroppedAnswer {
                subject: Subject::Clusters,
                reasons: refused_reasons(refused),
            }),
        }
    }

    // 2. Module decisions (judged or deferred).
    for (piece_id, piece) in old_answers {
        for (module, answer) in &piece.modules {
            let expected_piece = PieceId::module(module);
            if new_workbook.modules.contains_key(module) && *piece_id != expected_piece {
                dropped.push(DroppedAnswer {
                    subject: Subject::Module(module.clone()),
                    reasons: vec![format!(
                        "module:{module}'s decision belongs in {}",
                        expected_piece.0
                    )],
                });
                continue;
            }
            if let ModuleAnswer::Judged { cite, .. } = answer {
                let normalized = answers::normalize_citations(new_workbook, cite.clone());
                let changed = changed_citations(old_workbook, new_workbook, &normalized);
                if !changed.is_empty() {
                    dropped.push(DroppedAnswer {
                        subject: Subject::Module(module.clone()),
                        reasons: changed,
                    });
                    continue;
                }
            }
            let edit = match answer {
                ModuleAnswer::Judged {
                    concern,
                    kind,
                    cluster,
                    reason,
                    cite,
                } => Edit::Judge {
                    module: module.clone(),
                    concern: concern.clone(),
                    kind: kind.clone(),
                    cluster: cluster.clone(),
                    reason: reason.clone(),
                    cite: cite.clone(),
                },
                ModuleAnswer::Deferred { reason } => Edit::Defer {
                    module: module.clone(),
                    reason: reason.clone(),
                },
            };
            match answers::record_with_local_paths(new_workbook, &kept, edit, local_paths) {
                Ok(recorded) => {
                    kept = recorded.answers;
                    copied += 1;
                }
                Err(refused) => dropped.push(DroppedAnswer {
                    subject: Subject::Module(module.clone()),
                    reasons: refused_reasons(refused),
                }),
            }
        }
    }

    // 3. Relationships, preserving original relationship IDs so `BTreeMap`
    // iteration order (and first-citer hop roles) is unchanged even with 10+
    // relationships in a piece.
    for (piece_id, piece) in old_answers {
        for (id, relationship) in &piece.relationships {
            let subject = Subject::Relationship(id.clone());
            if !matches!(
                new_workbook.piece(piece_id).map(|p| &p.subject),
                Some(PieceSubject::Routes { .. })
            ) {
                dropped.push(DroppedAnswer {
                    subject,
                    reasons: vec![format!("{} is not a routes piece", piece_id.0)],
                });
                continue;
            }
            let normalized_cite =
                answers::normalize_citations(new_workbook, relationship.cite.clone());
            let mut reasons = changed_citations(old_workbook, new_workbook, &normalized_cite);
            let mut candidate = kept.clone();
            candidate
                .entry(piece_id.clone())
                .or_default()
                .relationships
                .insert(
                    id.clone(),
                    RelationshipAnswer {
                        kind: relationship.kind.clone(),
                        reason: relationship.reason.clone(),
                        cite: normalized_cite,
                    },
                );
            let review = checking::review_with_local_paths(new_workbook, &candidate, local_paths);
            reasons.extend(
                review
                    .problems
                    .into_iter()
                    .filter(|finding| finding.subject == subject)
                    .map(|finding| finding.message),
            );
            if reasons.is_empty() {
                kept = candidate;
                copied += 1;
            } else {
                dropped.push(DroppedAnswer { subject, reasons });
            }
        }
    }

    // 4. Set-aside routes.
    for (piece_id, piece) in old_answers {
        for (route, reason) in &piece.set_aside {
            let Some(canonical) = new_workbook.route_handle(route) else {
                dropped.push(DroppedAnswer {
                    subject: Subject::SetAside(route.clone()),
                    reasons: vec![format!("{route} is not a route in this graph")],
                });
                continue;
            };
            let owner = new_workbook
                .piece_of_route(&canonical)
                .expect("route_handle returns a route present in a piece");
            if owner.id != *piece_id {
                dropped.push(DroppedAnswer {
                    subject: Subject::SetAside(route.clone()),
                    reasons: vec![format!(
                        "{route} belongs in {}, not {}",
                        owner.id.0, piece_id.0
                    )],
                });
                continue;
            }
            if !same_evidence(old_workbook, new_workbook, &canonical) {
                dropped.push(DroppedAnswer {
                    subject: Subject::SetAside(route.clone()),
                    reasons: vec![format!("{canonical} changed in the new graph")],
                });
                continue;
            }
            let edit = Edit::SetAside {
                route: canonical,
                reason: reason.clone(),
            };
            match answers::record_with_local_paths(new_workbook, &kept, edit, local_paths) {
                Ok(recorded) => {
                    kept = recorded.answers;
                    copied += 1;
                }
                Err(refused) => dropped.push(DroppedAnswer {
                    subject: Subject::SetAside(route.clone()),
                    reasons: refused_reasons(refused),
                }),
            }
        }
    }

    CarriedOver {
        answers: kept,
        copied,
        dropped,
    }
}

/// Whether every piece in `workbook` is done under `answers`.
pub fn all_done(workbook: &Workbook, answers: &Answers) -> bool {
    checking::progress(workbook, answers)
        .into_iter()
        .all(|(_, progress)| progress == Progress::Done)
}

/// Whether `new` asks the same questions as `old`: same modules, fixed cluster
/// list, dependency uses, pieces and routes, and identical reference evidence
/// (endpoints, signatures, support, route ends, and files, ignoring the
/// graph/commit identifier and source line/byte-offset shifts).
pub fn same_questions(old: &Workbook, new: &Workbook) -> bool {
    old.modules == new.modules
        && old.fixed_clusters == new.fixed_clusters
        && old.uses == new.uses
        && piece_subjects(old).eq(piece_subjects(new))
        && old.refs.len() == new.refs.len()
        && old.refs.iter().all(|(handle, old_info)| {
            new.refs
                .get(handle)
                .is_some_and(|new_info| same_ref_evidence(old_info, new_info))
        })
}

fn piece_subjects(workbook: &Workbook) -> impl Iterator<Item = (&PieceId, &PieceSubject)> {
    workbook
        .pieces
        .iter()
        .map(|piece| (&piece.id, &piece.subject))
}

/// Returns a drop reason for each cited handle that still exists in
/// `new_workbook` but no longer identifies the same evidence as in
/// `old_workbook`. Handles missing from `new_workbook` are reported by the
/// normal citation checks.
fn changed_citations(old: &Workbook, new: &Workbook, cite: &[String]) -> Vec<String> {
    let mut reasons = Vec::new();
    for handle in cite {
        if !new.refs.contains_key(handle) {
            continue;
        }
        if !same_evidence(old, new, handle) {
            reasons.push(format!("{handle} changed in the new graph"));
        }
    }
    reasons
}

/// Whether `handle` resolves in both workbooks to the same evidence (modulo
/// source line/byte shifts). For routes, every fact handle named in the route's
/// full detail must also match.
fn same_evidence(old: &Workbook, new: &Workbook, handle: &str) -> bool {
    let (Some(old_info), Some(new_info)) = (old.refs.get(handle), new.refs.get(handle)) else {
        return false;
    };
    if !same_ref_evidence(old_info, new_info) {
        return false;
    }
    if handle.starts_with("route:") {
        for fact in route_fact_handles(&old_info.detail) {
            let (Some(old_fact), Some(new_fact)) = (old.refs.get(fact), new.refs.get(fact)) else {
                return false;
            };
            if !same_ref_evidence(old_fact, new_fact) {
                return false;
            }
        }
    }
    true
}

fn same_ref_evidence(a: &RefInfo, b: &RefInfo) -> bool {
    a.modules == b.modules
        && a.fact_kinds == b.fact_kinds
        && a.self_constructed == b.self_constructed
        && a.step_facts == b.step_facts
        && a.receiver_only_steps == b.receiver_only_steps
        && normalize_detail(&a.detail) == normalize_detail(&b.detail)
}

/// Extracts every `fact:<id>` handle referenced in a full route detail.
fn route_fact_handles(detail: &str) -> Vec<&str> {
    let mut handles = Vec::new();
    for line in detail.lines() {
        if let Some(pos) = find_route_fact_start(line)
            && let Some((handle, _)) = line[pos..].split_once(" (")
        {
            handles.push(handle);
        }
    }
    handles
}

/// Normalizes source line numbers and byte-offset ranges out of a rendered
/// `RefInfo.detail` while keeping file paths, item signatures, endpoints,
/// support conditions, and route ends intact.
fn normalize_detail(detail: &str) -> String {
    detail
        .lines()
        .map(normalize_detail_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_detail_line(line: &str) -> String {
    if let Some(span) = line.strip_prefix("  declared at ") {
        return format!("  declared at {}", normalize_span(span));
    }
    if let Some(span) = line.strip_prefix("  at ") {
        return format!("  at {}", normalize_span(span));
    }
    if let Some(without_close) = line.strip_suffix(')')
        && let Some(fact_pos) = find_route_fact_start(without_close)
        && let Some(open_rel) = without_close[fact_pos..].find(" (")
    {
        let brief_start = fact_pos + open_rel + 2;
        let brief = &without_close[brief_start..];
        if let Some((kind_part, span)) = brief.rsplit_once(" at ") {
            return format!(
                "{}{} at {})",
                &without_close[..brief_start],
                kind_part,
                normalize_span(span)
            );
        }
    }
    line.to_string()
}

fn find_route_fact_start(line: &str) -> Option<usize> {
    if line.starts_with("    fact:") {
        Some(4)
    } else {
        line.find(" fact:").map(|idx| idx + 1)
    }
}

/// Strips a trailing `:line`, `:line:col`, `:first-last`, or ` bytes start..end`
/// from a rendered span, keeping the file path.
fn normalize_span(mut span: &str) -> &str {
    if let Some((file, range)) = span.rsplit_once(" bytes ")
        && is_byte_range(range)
    {
        return file;
    }
    for _ in 0..2 {
        if let Some((prefix, suffix)) = span.rsplit_once(':')
            && is_line_spec(suffix)
        {
            span = prefix;
        } else {
            break;
        }
    }
    span
}

fn is_byte_range(text: &str) -> bool {
    let Some((start, end)) = text.split_once("..") else {
        return false;
    };
    is_digits(start) && is_digits(end)
}

fn is_line_spec(text: &str) -> bool {
    match text.split_once('-') {
        Some((first, last)) => is_digits(first) && is_digits(last),
        None => is_digits(text),
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn refused_reasons(refused: Refused) -> Vec<String> {
    refused
        .problems
        .into_iter()
        .map(|problem| problem.message)
        .collect()
}

#[cfg(test)]
mod tests;
