//! Checks answers against a workbook and assembles the evaluation.
//!
//! A problem stops the evaluation: a handle that does not resolve, a module
//! that is not in the graph, an unknown kind, an empty reason or concern, a
//! local path or expanded environment variable in answer text, a
//! judgment or relationship with no citations, or a cluster that is not
//! listed. A warning is kept with the answers for a reviewer: a module
//! judgment whose citations never touch the module, a relationship that
//! cites no route, a kind its evidence does not show, a `full-injection` on
//! a route starting at the implementer's own construction without a `wires`
//! judgment on its first step, an `adapted-injection` on a route none of
//! whose hops is marked as the adapting one, a moving role (`wires`,
//! `full-injection`, `adapted-injection`, or `supplies-input`) on a route
//! or fact that crosses between modules only into a method's receiver
//! (`self`), a relationship using an `other:` role, a
//! module that uses a module in a cluster listed above its own, or a
//! recorded cluster list that a fixed list replaces.
//!
//! The cluster list is the workbook's fixed list when it has one, and
//! otherwise the list recorded in the clusters piece. Clusters run from top
//! to bottom, so a module's cluster should sit at or above every cluster it
//! uses.

use crate::answers::{Answers, ModuleAnswer, RelationshipAnswer};
use crate::handles::Handle;
use crate::workbook::{PieceId, PieceSubject, RefInfo, Workbook};
use graph_evaluator::{
    ClusterName, Clusters, Decision, GraphEvaluation, ModuleJudgment, ModuleKind, Relationship,
    RelationshipKind,
};
use project_graph::{GraphId, GraphRef, ModuleId};
use std::collections::{BTreeMap, BTreeSet};

/// What a finding is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    /// A module's decision, by module identifier.
    Module(String),
    Clusters,
    /// A relationship, by its identifier.
    Relationship(String),
    /// A withdrawn relationship, by its identifier.
    Withdrawn(String),
    /// A route set aside, by its handle.
    SetAside(String),
    /// A set-aside route that was reopened, by its handle.
    Reopened(String),
    /// Set-aside routes reopened in a routes piece.
    ReopenedPiece(PieceId),
    /// A piece's answers as a whole.
    Piece(PieceId),
    /// Relationships using an `other:<name>` role.
    OtherRole(String),
}

/// The check that produced a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    // Problems.
    UnknownSubject,
    MalformedHandle,
    UnknownHandle,
    ModuleCited,
    WrongPiece,
    UnknownModuleKind,
    UnknownRelationshipKind,
    EmptyText,
    /// Answer text contains a machine-specific local path or an expanded
    /// colon-separated path list (such as `$PATH` expanded in double quotes).
    LocalPathInText,
    NoCitations,
    UnlistedCluster,
    DuplicateCluster,
    MissingClusterList,
    /// A cluster list was recorded for a workbook whose list is fixed.
    FixedClusterList,
    // Warnings.
    CitationOffSubject,
    NoRouteCited,
    KindNotShown,
    /// `full-injection` cites a route that starts at the implementer's own
    /// construction and pushes directly to another module without that first
    /// step being judged `wires`.
    FullInjectionFromImplementer,
    /// `adapted-injection` cites a route but no `adapted-injection`
    /// relationship cites a fact of any of its hops between modules, so the
    /// map cannot tell which step adapts the value.
    AdaptingHopMissing,
    /// A moving role (`wires`, `full-injection`, `adapted-injection`, or
    /// `supplies-input`) cites a route or fact that crosses between modules
    /// only into a method's receiver (`self`), which is use rather than a
    /// hand-off.
    MovingRoleOnMethodReceiver,
    /// One or more relationships use an `other:<name>` role.
    OtherRelationshipKind,
    /// A module uses a module whose cluster is listed above its own.
    UpwardDependency,
    /// A recorded cluster list is ignored because the workbook fixes the list.
    RecordedListIgnored,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub subject: Subject,
    pub rule: Rule,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Review {
    pub problems: Vec<Finding>,
    pub warnings: Vec<Finding>,
}

/// An evaluation assembled from answers with no problems.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assembled {
    pub evaluation: GraphEvaluation,
    pub warnings: Vec<Finding>,
}

/// Every problem and warning in the answers.
pub fn review(workbook: &Workbook, answers: &Answers) -> Review {
    review_with_local_paths(workbook, answers, &[])
}

/// Every problem and warning in the answers, also refusing any answer text
/// containing one of `local_paths` (such as the workbook directory or user's
/// home directory), a known local path prefix, or an expanded path list.
pub fn review_with_local_paths(
    workbook: &Workbook,
    answers: &Answers,
    local_paths: &[String],
) -> Review {
    let mut review = Review::default();
    let clusters = cluster_list(workbook, answers);
    let marked = Marked {
        wired: cited_by(answers, RelationshipKind::Wires),
        first: first_citers(answers),
    };
    for (piece_id, piece) in answers {
        let Some(found) = workbook.piece(piece_id) else {
            review.problem(
                Subject::Piece(piece_id.clone()),
                Rule::UnknownSubject,
                format!("{} is not a piece of this workbook", piece_id.0),
            );
            continue;
        };
        for (module, answer) in &piece.modules {
            check_module(
                workbook,
                &found.subject,
                module,
                answer,
                clusters,
                local_paths,
                &mut review,
            );
        }
        if piece.clusters.is_some() && found.subject != PieceSubject::Clusters {
            review.problem(
                Subject::Piece(piece_id.clone()),
                Rule::WrongPiece,
                "the cluster list belongs in the clusters piece".into(),
            );
        }
        for (id, relationship) in &piece.relationships {
            check_relationship(
                workbook,
                id,
                relationship,
                &marked,
                local_paths,
                &mut review,
            );
        }
        for (route, reason) in &piece.set_aside {
            let subject = Subject::SetAside(route.clone());
            let holds = matches!(&found.subject, PieceSubject::Routes { routes, .. } if routes.contains(route));
            if !holds {
                review.problem(
                    subject.clone(),
                    Rule::WrongPiece,
                    format!("{route} is not a route of {}", piece_id.0),
                );
            }
            if reason.trim().is_empty() {
                review.problem(
                    subject.clone(),
                    Rule::EmptyText,
                    "give a reason for setting the route aside".into(),
                );
            }
            if let Some(problem) = local_path_problem(
                subject,
                "reason",
                Some("--reason-file -"),
                reason,
                local_paths,
            ) {
                review.problems.push(problem);
            }
        }
    }
    if workbook.fixed_clusters.is_some() && recorded_list(answers).is_some() {
        review.warning(
            Subject::Clusters,
            Rule::RecordedListIgnored,
            "the recorded cluster list is ignored: this workbook's list is fixed".into(),
        );
    }
    for upward in upward_dependencies(workbook, answers) {
        review.warnings.push(upward.finding);
    }
    review.warnings.extend(other_role_warnings(answers));
    if let Some(list) = clusters {
        let mut seen = BTreeSet::new();
        for name in list {
            if !seen.insert(name) {
                review.problem(
                    Subject::Clusters,
                    Rule::DuplicateCluster,
                    format!("cluster {name:?} is listed more than once"),
                );
            }
            if name.trim().is_empty() {
                review.problem(
                    Subject::Clusters,
                    Rule::EmptyText,
                    "a cluster name is empty".into(),
                );
            }
            if let Some(problem) =
                local_path_problem(Subject::Clusters, "cluster name", None, name, local_paths)
            {
                review.problems.push(problem);
            }
        }
    } else if judged_modules(answers).next().is_some() {
        review.problem(
            Subject::Clusters,
            Rule::MissingClusterList,
            "modules are judged but no cluster list is recorded".into(),
        );
    }
    review
}

/// The evaluation, if the answers have no problems; otherwise the problems.
pub fn assemble(workbook: &Workbook, answers: &Answers) -> Result<Assembled, Vec<Finding>> {
    assemble_with_local_paths(workbook, answers, &[])
}

/// The evaluation, if the answers have no problems (including local paths in
/// `local_paths`); otherwise the problems.
pub fn assemble_with_local_paths(
    workbook: &Workbook,
    answers: &Answers,
    local_paths: &[String],
) -> Result<Assembled, Vec<Finding>> {
    let review = review_with_local_paths(workbook, answers, local_paths);
    if !review.problems.is_empty() {
        return Err(review.problems);
    }
    let refs = |cite: &[String]| -> Vec<GraphRef> {
        cite.iter()
            .filter_map(|text| Handle::parse(text).ok()?.graph_ref())
            .collect()
    };
    let list = cluster_list(workbook, answers).cloned().unwrap_or_default();
    let clusters = Clusters::new(list.into_iter().map(ClusterName).collect())
        .expect("the review rejects duplicate clusters");
    let mut modules = BTreeMap::new();
    let mut relationships = Vec::new();
    let mut set_aside = BTreeMap::new();
    for piece in answers.values() {
        for (route, reason) in &piece.set_aside {
            let Handle::Route(id) = Handle::parse(route).expect("the review checks route handles")
            else {
                unreachable!("the workbook holds only route handles");
            };
            set_aside.insert(id, reason.clone());
        }
        for (module, answer) in &piece.modules {
            let decision = match answer {
                ModuleAnswer::Judged {
                    concern,
                    kind,
                    cluster,
                    reason,
                    cite,
                } => Decision::Judged {
                    judgment: ModuleJudgment {
                        concern: concern.clone(),
                        kind: module_kind(kind).expect("the review rejects unknown kinds"),
                        cluster: ClusterName(cluster.clone()),
                    },
                    reason: reason.clone(),
                    evidence: refs(cite),
                },
                ModuleAnswer::Deferred { reason } => Decision::Deferred {
                    reason: reason.clone(),
                },
            };
            modules.insert(ModuleId(module.clone()), decision);
        }
        for relationship in piece.relationships.values() {
            relationships.push(Relationship {
                kind: relationship_kind(&relationship.kind)
                    .expect("the review rejects unknown kinds"),
                reason: relationship.reason.clone(),
                evidence: refs(&relationship.cite),
            });
        }
    }
    Ok(Assembled {
        evaluation: GraphEvaluation {
            graph: GraphId(workbook.graph.clone()),
            clusters,
            modules,
            relationships,
            set_aside,
        },
        warnings: review.warnings,
    })
}

/// How far each piece has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    NotStarted,
    /// Some of the piece's routes are covered.
    Partly {
        done: usize,
        of: usize,
    },
    Done,
}

/// Each piece's progress, in workbook order. A routes piece is done when
/// every route in it is cited by a relationship, in any piece, or set aside.
pub fn progress(workbook: &Workbook, answers: &Answers) -> Vec<(PieceId, Progress)> {
    let cited: BTreeSet<&str> = answers
        .values()
        .flat_map(|a| a.relationships.values())
        .flat_map(|r| r.cite.iter().map(String::as_str))
        .collect();
    let set_aside: BTreeSet<&str> = answers
        .values()
        .flat_map(|a| a.set_aside.keys().map(String::as_str))
        .collect();
    workbook
        .pieces
        .iter()
        .map(|piece| {
            let progress = match &piece.subject {
                PieceSubject::Module { module } => {
                    let decided = answers
                        .get(&piece.id)
                        .is_some_and(|a| a.modules.contains_key(module));
                    if decided {
                        Progress::Done
                    } else {
                        Progress::NotStarted
                    }
                }
                PieceSubject::Clusters => {
                    if cluster_list(workbook, answers).is_some() {
                        Progress::Done
                    } else {
                        Progress::NotStarted
                    }
                }
                PieceSubject::Routes { routes, .. } => {
                    let done = routes
                        .iter()
                        .filter(|r| cited.contains(r.as_str()) || set_aside.contains(r.as_str()))
                        .count();
                    match done {
                        0 => Progress::NotStarted,
                        d if d == routes.len() => Progress::Done,
                        d => Progress::Partly {
                            done: d,
                            of: routes.len(),
                        },
                    }
                }
            };
            (piece.id.clone(), progress)
        })
        .collect()
}

pub fn module_kind(text: &str) -> Option<ModuleKind> {
    match text {
        "logic" => Some(ModuleKind::Logic),
        "effect" => Some(ModuleKind::Effect),
        "composition" => Some(ModuleKind::Composition),
        "contract" => Some(ModuleKind::Contract),
        _ => None,
    }
}

/// What each relationship kind means, as both evaluators tell whoever judges
/// the routes: one indented bullet per kind, written as the answers spell it,
/// followed by guidance and examples for wiring, injection and adaptation
/// routes. Each gives the direction the map draws its arrow. An arrow of a
/// kind in which an implementation or value moves follows it.
pub const RELATIONSHIP_KINDS: &str = concat!(
    "   - direct-use: one module uses another's types, values or operations itself. Taking another module's type as a parameter type is direct use. Arrow: the module used -> its user.\n",
    "   - implements: one module implements a contract another defines. Arrow: the module that defines the contract -> the implementer.\n",
    "   - wires: a module receives an implementation from the module that implements it, either by constructing it there or by having the implementer construct its own implementation and hand it over. Holds for concrete types without a trait too, when the receiving module brokers the type for another module rather than using it itself. Arrow: the implementer -> the module that receives the implementation.\n",
    "   - full-injection: a module injects an implementation into another module whole and unchanged, for example as a constructor argument. The injecting module got it by wiring it or from an earlier full injection. Who defines the contract does not matter; often neither module does. When the receiving module also uses the implementation itself, record direct-use as well. Arrow: the module that injects -> the module that receives it.\n",
    "   - adapted-injection: a module adapts an implementation it got, for example by wrapping it to fit another contract or type, and injects the adapted one into another module. Show which method the receiver uses and what that method does with the implementation. Arrow: the module that adapts and injects -> the module that receives the adapted implementation.\n",
    "   - supplies-input: a module passes a value it obtained, such as one another module returned, into another module. Passing an implementation is wires or an injection instead. Arrow: the module that passes the value -> the module that receives it.\n",
    "   - incidental: a use beside the module's concern, such as logging. Arrow: the module used -> its user.\n",
    "   - other: only when none of the roles above fits; name it. Use it rarely; the checks warn whenever an other role is used. Do not use it when a program obtains an implementation from one module and passes it unchanged into another.\n",
    "\n",
    "   To tell `wires` from `direct-use`, ask what the middle module is doing: is it a matchmaker brokering an implementation between two modules (`wires`), or a user calling it for its own work (`direct-use`)? This holds for concrete types with no trait as well, not only trait implementations. When a module is both user and matchmaker, record both relationships so both arrows appear on the map.\n",
    "\n",
    "   Multi-hop routes are grouped under their first and last modules even when those two modules never name each other. When a program obtains an implementation from an implementer and passes it unchanged into another module (directly or through intermediate modules), that is wires followed by full-injection, not an other role. Judge that route as full-injection: the map gives the first step from the implementer to the wiring module wires, and each unchanged handoff full-injection. Judge a route that stops at the wiring module without passing the implementation on as wires.\n",
    "\n",
    "   Example: `disk` implements `store`'s contract, `app` constructs `disk::DiskStore` and passes it unchanged to `server`, and `server` passes it unchanged to `worker`. The route `disk -> app -> server -> worker` appears in `routes/disk+worker` even though `disk` and `worker` never name each other. Judge it `full-injection`, not `other:...`: on the map, `disk -> app` is `wires`, `app -> server` is `full-injection`, and `server -> worker` is `full-injection`. A route `disk -> app` where `app` constructs `DiskStore` without passing it further is `wires`.\n",
    "\n",
    "   When a module constructs its own implementation and hands it directly to another module, that first cross-module handoff is wires, not full-injection (whichever side makes the call): the implementer did not obtain the implementation from another module. Record direct-use as well for the builder's use of the trait or contract. Full-injection applies only when a receiving module passes the implementation on unchanged to a later module.\n",
    "\n",
    "   Example: `app` defines `FakeStore` (implementing `store`'s contract), constructs it inside `app`, and passes it to `server`, which passes it unchanged to `worker`. Record `implements` and `direct-use` between `app` and `store` for `app`'s implementation and use of the trait. For a route ending in `server` (`app -> app -> server`), judge it `wires`, not `full-injection`. For a route continuing to `worker` (`app -> app -> server -> worker`), judge the first handoff (`app -> server`, citing its handoff fact) as `wires` and the later unchanged pass-on (`server -> worker`, citing the route) as `full-injection`.\n",
    "\n",
    "   When you judge a route adapted-injection, mark the hop where the adaptation happens: cite that hop's fact in the adapted-injection relationship, along with the route. Only that step is adapted-injection on the map. The steps before it and after it pass the value on unchanged, so the map gives them wires and full-injection as above. If no hop is marked, the map shows every step as unchanged and the checks warn.\n",
    "\n",
    "   Example: `app` gets `rules`' `Rules` and passes it unchanged to `server`, which passes it unchanged to `mcp`. `mcp` wraps it in its own `ApiTokens` to fit `identity`'s contract and hands that to `identity`. Judge the route `rules -> app -> server -> mcp -> identity` adapted-injection, citing the route and the fact of the hop from `mcp` into `identity`. On the map, `rules -> app` is `wires`, `app -> server` and `server -> mcp` are `full-injection`, and `mcp -> identity` is `adapted-injection`.\n",
    "\n",
    "   Wiring a concrete type is often the first half of an adapted injection. A program wires in an implementation that does not fit a consumer's type or contract, adapts it in a program-side adapter, and injects the adapted value into the consumer. Unlike a standalone implementation such as `FakeStore`, the adapter wraps an implementation wired from another module, so handing the adapter to the consumer is `adapted-injection` (with its adapting hop marked), not `wires`. When the tracer starts a separate route at the adapter, judge the incoming route `wires` and the adapter's route `adapted-injection`, citing the adapting hop's fact. When one route runs straight through, judge that route `adapted-injection` and cite the adapting hop's fact.\n",
    "\n",
    "   Example: `claude` defines concrete `Claude` (no trait). `app` wires `Claude` in, wraps it in its own `ClaudeCommand` to fit a library `runner`'s command type, and passes `ClaudeCommand` to `runner`. Record `wires` on `claude -> app` (and `direct-use` too if `app` also uses `Claude` itself). For `ClaudeCommand`'s route into `runner` (`app -> app -> runner`), judge it `adapted-injection`, not `wires`, citing the route and the fact of the hop from `app` into `runner`. On the map, `claude -> app` is `wires` and `app -> runner` is `adapted-injection` (and any later unchanged pass-on from `runner` is `full-injection`). If one route runs straight through (`claude -> app -> runner`), judge it `adapted-injection` citing the route and the `app -> runner` hop fact: `claude -> app` takes `wires` and `app -> runner` takes `adapted-injection`.\n",
    "\n",
    "   Calling a method on a value, including a contract's provided methods or an extension trait's methods, is use, not a hand-off. In a route, such a step lands on `self` (shown as `self in item:...`), not on an argument. A route that ends by calling a method on the value ends at its last real hand-off: the map gives the `self` step no moving role. If a route crosses between modules only through steps into `self`, it carries no hand-off at all; judge it `direct-use` or set it aside, not `wires`, an injection or `supplies-input` (the checks warn if you do).\n",
    "\n",
    "   Example: `db-sqlite` implements `db`'s contract. On a route `db-sqlite -> app -> rules -> self in db::BackendExt::read`, `rules` calls the extension-trait method on the store it holds. The last real hand-off is `app -> rules`, so judge the route `full-injection` for `db-sqlite -> app` (`wires`) and `app -> rules` (`full-injection`), not injection into `db`. On a route `db-sqlite -> db-sqlite -> self in db::BackendConnection::connection` (or `self in db::Evolve::migrate`), `db-sqlite` calls `db`'s provided method on its own value with no hand-off to `db`: judge it `direct-use` or set it aside, not `wires`."
);

pub fn relationship_kind(text: &str) -> Option<RelationshipKind> {
    match text {
        "direct-use" => Some(RelationshipKind::DirectUse),
        "implements" => Some(RelationshipKind::Implements),
        "wires" => Some(RelationshipKind::Wires),
        "supplies-input" => Some(RelationshipKind::SuppliesInput),
        "full-injection" => Some(RelationshipKind::FullInjection),
        "adapted-injection" => Some(RelationshipKind::AdaptedInjection),
        "incidental" => Some(RelationshipKind::Incidental),
        _ => match text.strip_prefix("other:") {
            Some(name) if !name.trim().is_empty() => Some(RelationshipKind::Other(name.into())),
            _ => None,
        },
    }
}

impl Review {
    fn problem(&mut self, subject: Subject, rule: Rule, message: String) {
        self.problems.push(Finding {
            subject,
            rule,
            message,
        });
    }

    fn warning(&mut self, subject: Subject, rule: Rule, message: String) {
        self.warnings.push(Finding {
            subject,
            rule,
            message,
        });
    }
}

/// The cluster list in force: the workbook's fixed list, or else the
/// recorded one.
fn cluster_list<'a>(workbook: &'a Workbook, answers: &'a Answers) -> Option<&'a Vec<String>> {
    workbook
        .fixed_clusters
        .as_ref()
        .or_else(|| recorded_list(answers))
}

fn recorded_list(answers: &Answers) -> Option<&Vec<String>> {
    answers
        .get(&PieceId::clusters())
        .and_then(|a| a.clusters.as_ref())
}

/// A warning that a module uses a module in a higher cluster.
pub(crate) struct Upward {
    /// The used module. The finding's subject is the user.
    pub(crate) used: String,
    pub(crate) finding: Finding,
}

/// Each use of a module whose cluster is listed above the user's own, among
/// judged modules whose clusters are listed.
pub(crate) fn upward_dependencies(workbook: &Workbook, answers: &Answers) -> Vec<Upward> {
    let Some(list) = cluster_list(workbook, answers) else {
        return vec![];
    };
    let position = |cluster: &String| list.iter().position(|listed| listed == cluster);
    let placed: BTreeMap<&String, (&String, usize)> = judged_modules(answers)
        .filter_map(|(module, cluster)| Some((module, (cluster, position(cluster)?))))
        .collect();
    let mut upward = vec![];
    for (user, used_modules) in &workbook.uses {
        let Some((user_cluster, user_at)) = placed.get(user) else {
            continue;
        };
        for (used, fact) in used_modules {
            let Some((used_cluster, used_at)) = placed.get(used) else {
                continue;
            };
            if used_at < user_at {
                upward.push(Upward {
                    used: used.clone(),
                    finding: Finding {
                        subject: Subject::Module(user.clone()),
                        rule: Rule::UpwardDependency,
                        message: format!(
                            "module:{user} in cluster {user_cluster:?} uses module:{used} in cluster {used_cluster:?}, which is listed above it ({fact}); clusters run from top to bottom, so a module's cluster should sit at or above every cluster it uses"
                        ),
                    },
                });
            }
        }
    }
    upward
}

fn judged_modules(answers: &Answers) -> impl Iterator<Item = (&String, &String)> {
    answers
        .values()
        .flat_map(|a| &a.modules)
        .filter_map(|(module, answer)| match answer {
            ModuleAnswer::Judged { cluster, .. } => Some((module, cluster)),
            ModuleAnswer::Deferred { .. } => None,
        })
}

fn check_module(
    workbook: &Workbook,
    piece: &PieceSubject,
    module: &str,
    answer: &ModuleAnswer,
    clusters: Option<&Vec<String>>,
    local_paths: &[String],
    review: &mut Review,
) {
    let subject = Subject::Module(module.into());
    if !workbook.modules.contains_key(module) {
        review.problem(
            subject,
            Rule::UnknownSubject,
            format!("module:{module} is not in this graph"),
        );
        return;
    }
    if !matches!(piece, PieceSubject::Module { module: own } if own == module) {
        review.problem(
            subject.clone(),
            Rule::WrongPiece,
            format!("module:{module}'s decision belongs in module/{module}"),
        );
    }
    match answer {
        ModuleAnswer::Deferred { reason } => {
            if reason.trim().is_empty() {
                review.problem(
                    subject.clone(),
                    Rule::EmptyText,
                    "give a reason for deferring".into(),
                );
            }
            if let Some(problem) = local_path_problem(
                subject,
                "reason",
                Some("--reason-file -"),
                reason,
                local_paths,
            ) {
                review.problems.push(problem);
            }
        }
        ModuleAnswer::Judged {
            concern,
            kind,
            cluster,
            reason,
            cite,
        } => {
            if concern.trim().is_empty() {
                review.problem(
                    subject.clone(),
                    Rule::EmptyText,
                    "the concern is empty".into(),
                );
            }
            if let Some(problem) = local_path_problem(
                subject.clone(),
                "concern",
                Some("--concern-file -"),
                concern,
                local_paths,
            ) {
                review.problems.push(problem);
            }
            if reason.trim().is_empty() {
                review.problem(
                    subject.clone(),
                    Rule::EmptyText,
                    "the reason is empty".into(),
                );
            }
            if let Some(problem) = local_path_problem(
                subject.clone(),
                "reason",
                Some("--reason-file -"),
                reason,
                local_paths,
            ) {
                review.problems.push(problem);
            }
            if module_kind(kind).is_none() {
                review.problem(
                    subject.clone(),
                    Rule::UnknownModuleKind,
                    format!(
                        "{kind:?} is not a module kind: use logic, effect, composition or contract"
                    ),
                );
            }
            match clusters {
                Some(list) if !list.contains(cluster) => review.problem(
                    subject.clone(),
                    Rule::UnlistedCluster,
                    format!("cluster {cluster:?} is not in the cluster list"),
                ),
                _ if cluster.trim().is_empty() => review.problem(
                    subject.clone(),
                    Rule::EmptyText,
                    "the cluster is empty".into(),
                ),
                _ => {}
            }
            if let Some(problem) =
                local_path_problem(subject.clone(), "cluster", None, cluster, local_paths)
            {
                review.problems.push(problem);
            }
            let modules = check_citations(workbook, &subject, cite, review);
            if !modules.is_empty() && !modules.contains(module) {
                review.warning(
                    subject,
                    Rule::CitationOffSubject,
                    format!("none of the citations touches module:{module}"),
                );
            }
        }
    }
}

fn check_relationship(
    workbook: &Workbook,
    id: &str,
    relationship: &RelationshipAnswer,
    marked: &Marked,
    local_paths: &[String],
    review: &mut Review,
) {
    let subject = Subject::Relationship(id.into());
    let kind = relationship_kind(&relationship.kind);
    if kind.is_none() {
        review.problem(
            subject.clone(),
            Rule::UnknownRelationshipKind,
            format!(
                "{:?} is not a relationship kind: use direct-use, implements, wires, supplies-input, full-injection, adapted-injection, incidental or other:<name>",
                relationship.kind
            ),
        );
    }
    if let Some(RelationshipKind::Other(name)) = &kind
        && let Some(problem) = local_path_problem(
            subject.clone(),
            "relationship kind",
            None,
            name,
            local_paths,
        )
    {
        review.problems.push(problem);
    }
    if relationship.reason.trim().is_empty() {
        review.problem(
            subject.clone(),
            Rule::EmptyText,
            "the reason is empty".into(),
        );
    }
    if let Some(problem) = local_path_problem(
        subject.clone(),
        "reason",
        Some("--reason-file -"),
        &relationship.reason,
        local_paths,
    ) {
        review.problems.push(problem);
    }
    check_citations(workbook, &subject, &relationship.cite, review);
    let resolved: Vec<_> = relationship
        .cite
        .iter()
        .filter_map(|c| workbook.refs.get(c).map(|info| (c, info)))
        .collect();
    if !resolved.is_empty() && !resolved.iter().any(|(c, _)| c.starts_with("route:")) {
        review.warning(
            subject.clone(),
            Rule::NoRouteCited,
            "the relationship cites no route".into(),
        );
    }
    let implements = kind == Some(RelationshipKind::Implements);
    let shows_implements = resolved
        .iter()
        .any(|(_, info)| info.fact_kinds.contains("implements"));
    if implements && !resolved.is_empty() && !shows_implements {
        review.warning(
            subject.clone(),
            Rule::KindNotShown,
            "implements is claimed but no cited evidence holds an implements fact".into(),
        );
    }
    if kind.as_ref().is_some_and(is_moving_kind) {
        check_receiver_only_steps(&subject, &relationship.kind, &resolved, review);
    }
    if kind == Some(RelationshipKind::AdaptedInjection) {
        check_adapting_hop(&subject, &resolved, marked, review);
    }
    if kind == Some(RelationshipKind::FullInjection) {
        for (cited, info) in &resolved {
            let Some(sc) = &info.self_constructed else {
                continue;
            };
            if !sc.passes_on {
                review.warning(
                    subject.clone(),
                    Rule::FullInjectionFromImplementer,
                    format!(
                        "{cited} starts at {}'s own construction and hands it directly to {}; the first handoff from the implementer is wires, not full-injection",
                        sc.origin, sc.receiver
                    ),
                );
            } else {
                let first_step_wired = sc
                    .first_step_facts
                    .iter()
                    .any(|fact| marked.wired.contains(fact.as_str()));
                if !first_step_wired {
                    let via = if sc.first_step_facts.is_empty() {
                        String::new()
                    } else {
                        format!(" via {}", sc.first_step_facts.join(", "))
                    };
                    review.warning(
                        subject.clone(),
                        Rule::FullInjectionFromImplementer,
                        format!(
                            "{cited} starts at {}'s own construction, so its first step ({} -> {}{via}) is wires, not full-injection; judge that step as wires and keep full-injection for the later unchanged pass-on",
                            sc.origin, sc.origin, sc.receiver
                        ),
                    );
                }
            }
        }
    }
}

/// Whether in this role an implementation or value moves from one module to
/// another.
fn is_moving_kind(kind: &RelationshipKind) -> bool {
    matches!(
        kind,
        RelationshipKind::Wires
            | RelationshipKind::FullInjection
            | RelationshipKind::AdaptedInjection
            | RelationshipKind::SuppliesInput
    )
}

/// Warns when a moving relationship cites a route or fact that crosses between
/// project modules only into a method's receiver (`self`), which is use rather
/// than a hand-off.
fn check_receiver_only_steps(
    subject: &Subject,
    kind_text: &str,
    resolved: &[(&String, &RefInfo)],
    review: &mut Review,
) {
    for (cited, info) in resolved {
        if info.receiver_only_steps.is_empty() {
            continue;
        }
        let steps = info
            .receiver_only_steps
            .iter()
            .map(|(from, to)| format!("{from} -> {to}"))
            .collect::<Vec<_>>()
            .join(", ");
        let message = if cited.starts_with("route:") {
            format!(
                "{cited} crosses between modules ({steps}) only by calling a method on the value (`self`), which is use, not a hand-off; judge it direct-use or set it aside rather than {kind_text}"
            )
        } else {
            format!(
                "{cited} moves a value into a method's receiver (`self`, {steps}), which is use, not a hand-off; do not cite it for {kind_text}"
            )
        };
        review.warning(subject.clone(), Rule::MovingRoleOnMethodReceiver, message);
    }
}

/// What the relationships mark: everything `wires` relationships cite, and
/// for each cited handle the first relationship citing it.
struct Marked<'a> {
    wired: BTreeSet<&'a str>,
    first: BTreeMap<&'a str, (usize, Option<RelationshipKind>)>,
}

impl Marked<'_> {
    /// The kind the map gives a hop with these facts: that of the first
    /// relationship, in evaluation order, citing any of them. `map-builder`
    /// gives a hop only that one relationship's role.
    fn hop_kind(&self, facts: &[String]) -> Option<&RelationshipKind> {
        facts
            .iter()
            .filter_map(|fact| self.first.get(fact.as_str()))
            .min_by_key(|(order, _)| *order)
            .and_then(|(_, kind)| kind.as_ref())
    }
}

/// For each handle the relationships cite, the first relationship citing
/// it: its place in evaluation order, which [`assemble`] follows (piece by
/// piece, then relationship by relationship), and its kind.
fn first_citers(answers: &Answers) -> BTreeMap<&str, (usize, Option<RelationshipKind>)> {
    let mut first = BTreeMap::new();
    let relationships = answers
        .values()
        .flat_map(|piece| piece.relationships.values());
    for (order, relationship) in relationships.enumerate() {
        for cited in &relationship.cite {
            first
                .entry(cited.as_str())
                .or_insert_with(|| (order, relationship_kind(&relationship.kind)));
        }
    }
    first
}

/// Everything the answers' relationships of `kind` cite.
fn cited_by(answers: &Answers, kind: RelationshipKind) -> BTreeSet<&str> {
    answers
        .values()
        .flat_map(|piece| piece.relationships.values())
        .filter(|rel| relationship_kind(&rel.kind).as_ref() == Some(&kind))
        .flat_map(|rel| rel.cite.iter().map(String::as_str))
        .collect()
}

/// How many hop facts an adapting-hop warning lists before counting the rest.
const SHOWN_STEP_FACTS: usize = 6;

/// Warns for each route an adapted injection cites when none of its hops
/// between modules is adapted on the map: a hop takes the kind of the first
/// relationship citing one of its facts, which must be adapted-injection.
/// Without such a hop, every step passes the value on in full.
fn check_adapting_hop(
    subject: &Subject,
    resolved: &[(&String, &RefInfo)],
    marked: &Marked,
    review: &mut Review,
) {
    for (cited, info) in resolved {
        if !cited.starts_with("route:") || info.step_facts.is_empty() {
            continue;
        }
        let facts: Vec<&str> = info
            .step_facts
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let adapted = info
            .step_facts
            .iter()
            .any(|hop| marked.hop_kind(hop) == Some(&RelationshipKind::AdaptedInjection));
        if adapted {
            continue;
        }
        let mut shown = facts[..facts.len().min(SHOWN_STEP_FACTS)].join(", ");
        if facts.len() > SHOWN_STEP_FACTS {
            shown.push_str(&format!(" and {} more", facts.len() - SHOWN_STEP_FACTS));
        }
        review.warning(
            subject.clone(),
            Rule::AdaptingHopMissing,
            format!(
                "{cited} is judged adapted-injection, but no hop of it is marked as the adapting one, so the map shows every step as passing the value on unchanged; cite the fact of the hop where the value is adapted in an adapted-injection relationship, with no earlier relationship citing that hop's facts (its hops between modules hold {shown})"
            ),
        );
    }
}

/// Checks each citation and returns the modules the resolved ones touch.
fn check_citations(
    workbook: &Workbook,
    subject: &Subject,
    cite: &[String],
    review: &mut Review,
) -> BTreeSet<String> {
    if cite.is_empty() {
        review.problem(
            subject.clone(),
            Rule::NoCitations,
            "cite at least one route, fact or item".into(),
        );
    }
    let mut modules = BTreeSet::new();
    for text in cite {
        match Handle::parse(text) {
            Err(error) => review.problem(subject.clone(), Rule::MalformedHandle, error.to_string()),
            Ok(Handle::Module(_)) => review.problem(
                subject.clone(),
                Rule::ModuleCited,
                format!("{text} is a module; cite a route, fact or item as evidence"),
            ),
            Ok(_) => match workbook.refs.get(text) {
                Some(info) => modules.extend(info.modules.iter().cloned()),
                None => review.problem(
                    subject.clone(),
                    Rule::UnknownHandle,
                    format!("{text} is not in this graph"),
                ),
            },
        }
    }
    modules
}

/// How many relationship identifiers an `other:` warning names before counting the rest.
const SHOWN_OTHER_RELATIONSHIPS: usize = 3;

/// One warning per distinct `other:<name>` role used in the answers, ordered
/// by relationship count descending and then by name.
fn other_role_warnings(answers: &Answers) -> Vec<Finding> {
    let mut groups: BTreeMap<String, (Vec<&str>, BTreeSet<&str>)> = BTreeMap::new();
    for piece in answers.values() {
        for (id, relationship) in &piece.relationships {
            if let Some(RelationshipKind::Other(name)) = relationship_kind(&relationship.kind) {
                let (ids, routes) = groups.entry(name).or_default();
                ids.push(id.as_str());
                for cited in &relationship.cite {
                    if matches!(Handle::parse(cited), Ok(Handle::Route(_))) {
                        routes.insert(cited.as_str());
                    }
                }
            }
        }
    }
    let mut ordered: Vec<_> = groups.into_iter().collect();
    ordered.sort_by(|(a_name, (a_ids, _)), (b_name, (b_ids, _))| {
        b_ids
            .len()
            .cmp(&a_ids.len())
            .then_with(|| a_name.cmp(b_name))
    });
    ordered
        .into_iter()
        .map(|(name, (ids, routes))| {
            let rel_word = if ids.len() == 1 {
                "relationship"
            } else {
                "relationships"
            };
            let route_word = if routes.len() == 1 { "route" } else { "routes" };
            let shown: Vec<&str> = ids.iter().copied().take(SHOWN_OTHER_RELATIONSHIPS).collect();
            let examples = match ids.len().saturating_sub(SHOWN_OTHER_RELATIONSHIPS) {
                0 => shown.join(", "),
                more => format!("{} and {more} more", shown.join(", ")),
            };
            let guidance = match suggest_defined_role(&name) {
                Some(suggestion) => format!("prefer a defined role when one fits: {suggestion}"),
                None => "prefer a defined role (direct-use, implements, wires, full-injection, adapted-injection, supplies-input, incidental) when one fits".into(),
            };
            let message = format!(
                "other:{name} is used in {} {rel_word} ({examples}), citing {} {route_word}; {guidance}",
                ids.len(),
                routes.len()
            );
            Finding {
                subject: Subject::OtherRole(name),
                rule: Rule::OtherRelationshipKind,
                message,
            }
        })
        .collect()
}

/// Suggests a defined role when an `other:<name>` label matches a known pattern.
fn suggest_defined_role(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.contains("adapt") || lower.contains("wrap") {
        return Some(
            "if a module adapts or wraps an implementation and injects it, use adapted-injection",
        );
    }
    if lower.contains("inject")
        || lower.contains("pass-through")
        || lower.contains("passthrough")
        || lower.contains("passed-through")
        || lower.contains("through-program")
        || lower.contains("via-program")
        || (lower.contains("implementation")
            && (lower.contains("runtime")
                || lower.contains("through")
                || lower.contains("program")
                || lower.contains("receiv")
                || lower.contains("pass")
                || lower.contains("forward")
                || lower.contains("provid")
                || lower.contains("deliver")))
    {
        return Some(
            "a program obtaining an implementation and passing it unchanged into another module is wires followed by full-injection; judge multi-hop routes as full-injection",
        );
    }
    if lower.contains("wire") || lower.contains("wiring") || lower.contains("construct") {
        return Some(
            "a module obtaining an implementation from its implementer is wires (or full-injection if the route continues into another module unchanged)",
        );
    }
    if lower.contains("implement") {
        return Some("a module implementing another's contract is implements");
    }
    if lower.contains("suppl")
        || lower.contains("input")
        || lower.contains("data-flow")
        || lower.contains("dataflow")
        || lower.contains("value-flow")
    {
        return Some(
            "passing a value into another module is supplies-input (passing an implementation is wires or full-injection)",
        );
    }
    if lower.contains("incidental")
        || lower.contains("log")
        || lower.contains("metric")
        || lower.contains("telemetry")
        || lower.contains("tracing")
        || lower.contains("diagnostic")
    {
        return Some("a use beside the module's concern, such as logging, is incidental");
    }
    if lower.contains("direct")
        || lower.contains("call")
        || lower.contains("import")
        || lower.contains("type-ref")
        || lower.contains("type-use")
        || lower.contains("reexport")
        || lower.contains("re-export")
    {
        return Some("using another module's types, values or operations directly is direct-use");
    }
    None
}

/// Known machine-specific path prefixes that should not appear in answer text.
const LOCAL_PATH_PREFIXES: [&str; 5] =
    ["/home/", "/Users/", "/tmp/", "/private/tmp/", "/workspace/"];

/// Maximum characters shown when previewing an expanded path list in an error.
const PATH_LIST_PREVIEW_CHARS: usize = 48;

/// Checks one free-text field for an expanded colon-separated path list or a
/// machine-specific local path. Returns a problem explaining why the text was
/// refused and how to resubmit.
pub(crate) fn local_path_problem(
    subject: Subject,
    field: &str,
    file_flag: Option<&str>,
    text: &str,
    local_paths: &[String],
) -> Option<Finding> {
    let resubmit = match file_flag {
        Some(flag) => format!(
            "remove local paths and resubmit with `{flag}` in a single-quoted heredoc (`<<'EOF' ... EOF`) instead of double quotes"
        ),
        None => {
            "remove local paths and resubmit using single quotes instead of double quotes".into()
        }
    };
    if let Some(preview) = find_expanded_path_list(text) {
        return Some(Finding {
            subject,
            rule: Rule::LocalPathInText,
            message: format!(
                "the {field} looks like an expanded environment variable (a colon-separated path list starting with `{preview}`), which usually happens when text naming `$VAR` is passed in double quotes; {resubmit}"
            ),
        });
    }
    if let Some(matched) = find_local_path(text, local_paths) {
        return Some(Finding {
            subject,
            rule: Rule::LocalPathInText,
            message: format!(
                "the {field} contains a local path (`{matched}`), which leaks machine-specific folders into the map (often when a shell expands `$VAR` in double quotes); {resubmit}"
            ),
        });
    }
    None
}

/// Finds a colon-separated list of POSIX absolute paths inside `text`, such as
/// an expanded `$PATH`, and returns a short preview of it.
fn find_expanded_path_list(text: &str) -> Option<String> {
    for raw in text.split_whitespace() {
        let trimmed = raw.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '.'
            )
        });
        let candidate = strip_env_assignment(trimmed);
        let mut run_start: Option<usize> = None;
        let mut run_count: usize = 0;
        let mut offset = 0;
        for segment in candidate.split(':') {
            let seg_start = offset;
            let seg_end = offset + segment.len();
            offset = seg_end + 1;
            if is_posix_abs_segment(segment) {
                let start = *run_start.get_or_insert(seg_start);
                run_count += 1;
                let run_len = seg_end - start;
                if run_count >= 3 || (run_count >= 2 && run_len >= 12) {
                    return Some(preview_text(
                        &candidate[start..seg_end],
                        PATH_LIST_PREVIEW_CHARS,
                    ));
                }
            } else {
                run_start = None;
                run_count = 0;
            }
        }
    }
    None
}

/// Strips a leading `VAR=` assignment prefix when `VAR` is a shell identifier.
fn strip_env_assignment(token: &str) -> &str {
    let Some((name, rest)) = token.split_once('=') else {
        return token;
    };
    let mut chars = name.chars();
    let valid_first = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid_first && valid_rest {
        rest
    } else {
        token
    }
}

fn is_posix_abs_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    matches!(chars.next(), Some('/')) && matches!(chars.next(), Some(c) if c != '/')
}

fn preview_text(text: &str, max_chars: usize) -> String {
    let mut end = text.len();
    for (count, (index, _)) in text.char_indices().enumerate() {
        if count == max_chars {
            end = index;
            break;
        }
    }
    if end < text.len() {
        format!("{}...", &text[..end])
    } else {
        text.to_string()
    }
}

/// Finds a caller-supplied local path (such as the workbook folder or user
/// home) or a known machine-specific path prefix inside `text`.
fn find_local_path<'a>(text: &'a str, local_paths: &'a [String]) -> Option<&'a str> {
    for raw in local_paths {
        let trimmed = raw.trim_end_matches(['/', '\\']);
        if !is_absolute_local_path(trimmed) {
            continue;
        }
        for (start, _) in text.match_indices(trimmed) {
            if left_path_boundary(text, start) && right_path_boundary(text, start + trimmed.len()) {
                return Some(trimmed);
            }
        }
    }
    for prefix in LOCAL_PATH_PREFIXES {
        for (start, _) in text.match_indices(prefix) {
            if left_path_boundary(text, start) {
                return Some(prefix);
            }
        }
    }
    let windows_users = ":\\Users\\";
    for (start, _) in text.match_indices(windows_users) {
        if start >= 1
            && text.as_bytes()[start - 1].is_ascii_alphabetic()
            && left_path_boundary(text, start - 1)
        {
            return Some(&text[start - 1..start + windows_users.len()]);
        }
    }
    None
}

fn is_absolute_local_path(path: &str) -> bool {
    if path.len() < 3 {
        return false;
    }
    if path.starts_with('/') {
        return true;
    }
    let bytes = path.as_bytes();
    bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'/' | b'\\')
}

fn left_path_boundary(text: &str, start: usize) -> bool {
    match text[..start].chars().next_back() {
        None => true,
        Some(c) => !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.' | '/' | '\\'),
    }
}

fn right_path_boundary(text: &str, end: usize) -> bool {
    match text[end..].chars().next() {
        None => true,
        Some(c) => !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'),
    }
}

#[cfg(test)]
mod tests;
