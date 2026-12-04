//! Carrying still-valid answers from an older workbook into a fresh workbook.
//!
//! Pure logic with no file-system access: [`carry_over`] replays every old
//! answer against the new workbook using the normal answer checks (including
//! citation resolution and the local-path rule), keeps those that pass, and
//! reports every dropped answer with the reasons it failed.

use crate::answers::{self, Answers, Edit, ModuleAnswer, Refused};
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

/// Copies each answer from `old_answers` whose citations still resolve in
/// `new_workbook` and that passes the normal checks (including `local_paths`),
/// leaving anything stale or invalid out and recording why each was dropped.
pub fn carry_over(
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

    // 3. Relationships.
    for (piece_id, piece) in old_answers {
        for (id, relationship) in &piece.relationships {
            let edit = Edit::Relate {
                piece: piece_id.clone(),
                kind: relationship.kind.clone(),
                reason: relationship.reason.clone(),
                cite: relationship.cite.clone(),
            };
            match answers::record_with_local_paths(new_workbook, &kept, edit, local_paths) {
                Ok(recorded) => {
                    kept = recorded.answers;
                    copied += 1;
                }
                Err(refused) => dropped.push(DroppedAnswer {
                    subject: Subject::Relationship(id.clone()),
                    reasons: refused_reasons(refused),
                }),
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
/// list, dependency uses, pieces and routes, and structural handle metadata,
/// ignoring the graph/commit identifier and source line-number shifts.
pub fn same_questions(old: &Workbook, new: &Workbook) -> bool {
    old.modules == new.modules
        && old.fixed_clusters == new.fixed_clusters
        && old.uses == new.uses
        && piece_subjects(old).eq(piece_subjects(new))
        && old.refs.len() == new.refs.len()
        && old.refs.iter().all(|(handle, old_info)| {
            new.refs
                .get(handle)
                .is_some_and(|new_info| same_ref_structure(old_info, new_info))
        })
}

fn piece_subjects(workbook: &Workbook) -> impl Iterator<Item = (&PieceId, &PieceSubject)> {
    workbook
        .pieces
        .iter()
        .map(|piece| (&piece.id, &piece.subject))
}

fn same_ref_structure(a: &RefInfo, b: &RefInfo) -> bool {
    a.modules == b.modules
        && a.fact_kinds == b.fact_kinds
        && a.self_constructed == b.self_constructed
        && a.step_facts == b.step_facts
        && a.receiver_only_steps == b.receiver_only_steps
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
