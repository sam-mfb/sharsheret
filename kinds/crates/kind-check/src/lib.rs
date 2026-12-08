//! Checks each module's declared kind against what its code does.
//!
//! An effect is a call to an outside operation the declarations classify as
//! an effect, or a foreign call. A module **performs** an effect when its own
//! code makes such a call. It **reaches** one when it calls a function in
//! another project module that performs or reaches one, by a call the
//! caller chose. A call to injected code, such as a method of a generic
//! parameter, reaches nothing: the effect belongs to whoever supplied it.
//!
//! The rules, by declared kind:
//!
//! - logic and contract: perform no effect and reach none.
//! - composition: perform no effect; reaching effects is its job. Its
//!   bodies only wire: they call, build values, bind names and return.
//!   A body with logic, such as a branch, loop or operator, needs a waiver.
//! - effect: perform at least one effect.
//! - logic and effect: depend on no effect or composition module.
//! - contract: hold no bodies, only declarations, and depend only on other
//!   contracts. Fewer than two other modules depending on it is a warning:
//!   a contract stands between modules.
//!
//! A waiver for `effect` approves an effect site inside the code it covers,
//! in a module whose kind forbids it. A waived site does not count as
//! performed, so it does not make callers reach an effect either. A waiver
//! for `logic` approves the bodies it covers in a contract, and the bodies
//! with logic it covers in a composition module. A waiver that
//! approves nothing is reported. A label may also approve dependencies the
//! rules forbid, and a contract with few dependents.
//!
//! Calls into outside packages that no declaration classifies are
//! undetermined. They are reported, never assumed pure or effectful.
//!
//! The check also infers a kind from the code alone: effect if the module
//! performs an effect; composition if it reaches one or depends on an effect
//! or composition module; contract if it holds no bodies but those waived;
//! logic otherwise.

mod render;
#[cfg(test)]
mod tests;

use effect_declarations::{Classification, Declarations};
use kind_facts::{CallTarget, FunctionId, PackageName, ProjectFacts, Span};
use module_label::{Kind, LabelState, ModuleName, Modules};
use std::collections::{BTreeMap, BTreeSet};
use waivers::Rule;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The code contradicts the module's label or the rules.
    Violation,
    /// Something to look at that is not a contradiction.
    Warning,
    /// Information, such as an approved exception or a gap in the facts.
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub module: Option<ModuleName>,
    /// A short name for the rule, such as `performs-effect`.
    pub rule: &'static str,
    pub message: String,
    /// The first place the finding applies, in source order.
    pub at: Option<Span>,
    /// How many more places it applies to.
    pub more: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSummary {
    pub packages: Vec<PackageName>,
    pub declared: Option<Kind>,
    pub inferred: Kind,
    /// Effect sites performed and not waived.
    pub performs: usize,
    pub waived: usize,
    /// Calls into other modules that reach an effect.
    pub reaches: usize,
    /// Calls into outside operations no declaration classifies.
    pub undetermined: usize,
    /// Bodies not waived.
    pub code: usize,
    /// Bodies approved by a waiver.
    pub code_waived: usize,
    /// Bodies with logic, not waived.
    pub logic: usize,
    /// Bodies with logic approved by a waiver.
    pub logic_waived: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub modules: BTreeMap<ModuleName, ModuleSummary>,
    pub findings: Vec<Finding>,
    /// The declaration files used, uppermost first.
    pub declaration_sources: Vec<String>,
}

impl Report {
    pub fn count(&self, severity: Severity) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == severity)
            .count()
    }
}

struct ActiveWaiver {
    module: ModuleName,
    rule: Rule,
    covers: Span,
    at: Span,
    used: bool,
}

/// An effect site in project code.
struct EffectSite {
    caller: FunctionId,
    operation: String,
    category: String,
    at: Span,
    waived: bool,
}

pub fn check(facts: &ProjectFacts, modules: &Modules, declarations: &Declarations) -> Report {
    let mut findings = Vec::new();
    let kind_of = |module: &ModuleName| match modules.modules.get(module).map(|m| &m.label) {
        Some(LabelState::Labeled(label)) => Some(label.kind),
        _ => None,
    };
    let module_of = |package: &PackageName| module_of(modules, package);

    let mut active = read_directives(facts, modules, &mut findings);

    // Bodies, with those a waiver approves: any body in a contract, and a
    // body with logic in a composition module.
    let mut bodies: Vec<(ModuleName, &kind_facts::Body, bool)> = Vec::new();
    for body in &facts.bodies {
        let module = module_of(&body.package);
        let needs_waiver = match kind_of(&module) {
            Some(Kind::Contract) => true,
            Some(Kind::Composition) => !body.logic.is_empty(),
            _ => false,
        };
        let waived = needs_waiver
            && active
                .iter_mut()
                .find(|w| {
                    w.rule == Rule::Logic && w.module == module && w.covers.contains(&body.at)
                })
                .map(|w| w.used = true)
                .is_some();
        bodies.push((module, body, waived));
    }

    // How many other modules depend on each module.
    let mut dependents: BTreeMap<&ModuleName, usize> = BTreeMap::new();
    for (name, module) in &modules.modules {
        for dependency in module.dependencies.iter().filter(|d| *d != name) {
            *dependents.entry(dependency).or_default() += 1;
        }
    }

    // Classify every call.
    let mut sites = Vec::new();
    let mut undetermined: BTreeMap<(ModuleName, String), Vec<Span>> = BTreeMap::new();
    let mut edges: Vec<(&FunctionId, &FunctionId, &str, &Span)> = Vec::new();
    for call in &facts.calls {
        let module = &module_of(&call.caller.package);
        let (operation, category) = match &call.target {
            CallTarget::Project { function, name } => {
                edges.push((&call.caller, function, name, &call.at));
                continue;
            }
            CallTarget::Injected => continue,
            CallTarget::Foreign { path } => (path.clone(), "foreign".to_string()),
            CallTarget::External { package, path } => {
                match declarations.classify(package, path).classification {
                    Classification::Pure => continue,
                    Classification::Undetermined => {
                        undetermined
                            .entry((module.clone(), package.clone()))
                            .or_default()
                            .push(call.at.clone());
                        continue;
                    }
                    Classification::Effect(category) => (path.clone(), category),
                }
            }
        };
        // Waivers matter only where the module's kind forbids the effect.
        let waived = kind_of(module) != Some(Kind::Effect)
            && active
                .iter_mut()
                .find(|w| {
                    w.rule == Rule::Effect && &w.module == module && w.covers.contains(&call.at)
                })
                .map(|w| w.used = true)
                .is_some();
        sites.push(EffectSite {
            caller: call.caller.clone(),
            operation,
            category,
            at: call.at.clone(),
            waived,
        });
    }

    // Which functions reach an unwaived effect, with one effect as witness.
    let mut witness: BTreeMap<&FunctionId, String> = BTreeMap::new();
    for site in sites.iter().filter(|s| !s.waived) {
        witness
            .entry(&site.caller)
            .or_insert_with(|| site.operation.clone());
    }
    edges.sort();
    loop {
        let mut changed = false;
        for (caller, callee, _, _) in &edges {
            if !witness.contains_key(caller)
                && let Some(effect) = witness.get(callee).cloned()
            {
                witness.insert(caller, effect);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut summaries = BTreeMap::new();
    for (name, module) in &modules.modules {
        let declared = kind_of(name);
        let own: Vec<&EffectSite> = sites
            .iter()
            .filter(|s| &module_of(&s.caller.package) == name)
            .collect();
        let performed: Vec<&EffectSite> = own.iter().copied().filter(|s| !s.waived).collect();
        let reaches: Vec<_> = edges
            .iter()
            .filter(|(caller, callee, _, _)| {
                &module_of(&caller.package) == name
                    && &module_of(&callee.package) != name
                    && witness.contains_key(callee)
            })
            .collect();
        let undetermined_here: Vec<(&String, &Vec<Span>)> = undetermined
            .iter()
            .filter(|((module, _), _)| module == name)
            .map(|((_, package), spans)| (package, spans))
            .collect();
        let undetermined_count = undetermined_here.iter().map(|(_, s)| s.len()).sum();
        let on_effects =
            |d: &&ModuleName| matches!(kind_of(d), Some(Kind::Effect | Kind::Composition));
        let effect_dependencies = module.dependencies.iter().filter(on_effects).count();
        let forbidden_dependencies: Vec<&ModuleName> = match kind_of(name) {
            Some(Kind::Composition) => vec![],
            Some(Kind::Contract) => module
                .dependencies
                .iter()
                .filter(|d| kind_of(d).is_some_and(|k| k != Kind::Contract))
                .collect(),
            _ => module.dependencies.iter().filter(on_effects).collect(),
        };
        let own_bodies: Vec<(&kind_facts::Body, bool)> = bodies
            .iter()
            .filter(|(module, _, _)| module == name)
            .map(|(_, body, waived)| (*body, *waived))
            .collect();
        let code: Vec<&kind_facts::Body> = own_bodies
            .iter()
            .filter(|(_, waived)| !waived)
            .map(|(body, _)| *body)
            .collect();
        let logic: Vec<&kind_facts::Body> = code
            .iter()
            .copied()
            .filter(|body| !body.logic.is_empty())
            .collect();
        let logic_waived = own_bodies
            .iter()
            .filter(|(body, waived)| *waived && !body.logic.is_empty())
            .count();

        let inferred = if !performed.is_empty() {
            Kind::Effect
        } else if !reaches.is_empty() || effect_dependencies > 0 {
            Kind::Composition
        } else if code.is_empty() {
            Kind::Contract
        } else {
            Kind::Logic
        };
        summaries.insert(
            name.clone(),
            ModuleSummary {
                packages: module.packages.iter().cloned().collect(),
                declared,
                inferred,
                performs: performed.len(),
                waived: own.len() - performed.len(),
                reaches: reaches.len(),
                undetermined: undetermined_count,
                code: code.len(),
                code_waived: own_bodies.len() - code.len(),
                logic: logic.len(),
                logic_waived,
            },
        );

        let mut add = |severity, rule, message: String, spans: Vec<&Span>| {
            let mut spans = spans;
            spans.sort();
            findings.push(Finding {
                severity,
                module: Some(name.clone()),
                rule,
                message,
                at: spans.first().map(|s| (*s).clone()),
                more: spans.len().saturating_sub(1),
            });
        };

        let label = match &module.label {
            LabelState::Labeled(label) => label,
            LabelState::Invalid(message) => {
                add(
                    Severity::Violation,
                    "label",
                    format!("its label file cannot be read: {message}"),
                    vec![],
                );
                continue;
            }
            LabelState::Missing => {
                add(
                    Severity::Warning,
                    "label",
                    format!("has no label file; its code looks like {inferred}"),
                    vec![],
                );
                continue;
            }
        };
        let kind = label.kind;

        // Effects performed where the kind forbids them, one finding per operation.
        if kind != Kind::Effect {
            for ((category, operation), spans) in group(
                performed
                    .iter()
                    .map(|s| ((s.category.clone(), s.operation.clone()), &s.at)),
            ) {
                add(
                    Severity::Violation,
                    "performs-effect",
                    format!("is {kind} but performs an effect ({category}): {operation}"),
                    spans,
                );
            }
        }
        // Effects reached where the kind forbids them, one finding per callee.
        if matches!(kind, Kind::Logic | Kind::Contract) {
            for ((through, callee, effect), spans) in
                group(reaches.iter().map(|(_, callee, n, at)| {
                    (
                        (
                            module_of(&callee.package),
                            n.to_string(),
                            witness[callee].clone(),
                        ),
                        *at,
                    )
                }))
            {
                add(
                    Severity::Violation,
                    "reaches-effect",
                    format!(
                        "is {kind} but calls {callee} in {through}, which reaches an effect: {effect}"
                    ),
                    spans,
                );
            }
        }
        if kind == Kind::Effect && own.is_empty() {
            if undetermined_count > 0 {
                add(
                    Severity::Warning,
                    "performs-no-effect",
                    format!(
                        "is effect but performs no declared effect; {undetermined_count} calls into undeclared packages might"
                    ),
                    vec![],
                );
            } else {
                add(
                    Severity::Violation,
                    "performs-no-effect",
                    "is effect but performs no effect".to_string(),
                    vec![],
                );
            }
        }
        // Undetermined calls matter where effects are forbidden. Where one is
        // required and none is found, the warning above counts them.
        if matches!(kind, Kind::Logic | Kind::Contract) {
            for (package, spans) in &undetermined_here {
                add(
                    Severity::Warning,
                    "undetermined",
                    format!("calls {package}, which no declaration classifies"),
                    spans.iter().collect(),
                );
            }
        }
        if kind == Kind::Composition {
            for body in &logic {
                add(
                    Severity::Violation,
                    "composition-logic",
                    format!(
                        "is composition but {} does more than wire, such as a branch, loop or operator",
                        body.name
                    ),
                    body.logic.iter().collect(),
                );
            }
        }
        if kind == Kind::Contract {
            for body in &code {
                add(
                    Severity::Violation,
                    "contract-code",
                    format!("is contract but holds code: {}", body.name),
                    vec![&body.at],
                );
            }
            let count = dependents.get(name).copied().unwrap_or(0);
            if count < 2 {
                let depends = match count {
                    0 => "no other module depends on it".to_string(),
                    _ => "only one other module depends on it".to_string(),
                };
                match &label.allow_few_dependents {
                    Some(reason) => add(
                        Severity::Note,
                        "contract-dependents",
                        format!("is contract and {depends}, allowed by its label: {reason}"),
                        vec![],
                    ),
                    None => add(
                        Severity::Warning,
                        "contract-dependents",
                        format!(
                            "is contract but {depends}; a contract stands between at least two modules"
                        ),
                        vec![],
                    ),
                }
            }
        }
        if label.allow_few_dependents.is_some()
            && (kind != Kind::Contract || dependents.get(name).copied().unwrap_or(0) >= 2)
        {
            add(
                Severity::Warning,
                "unused-allowance",
                "its label allows few dependents, which needs no allowance".to_string(),
                vec![],
            );
        }
        // Rule 3.9: only composition depends on effect or composition
        // modules; a contract depends only on contracts.
        for dependency in &forbidden_dependencies {
            let dependency_kind = kind_of(dependency).map(Kind::name).unwrap_or("?");
            let rule = if kind == Kind::Contract {
                "a contract may depend only on other contracts"
            } else {
                "only composition may depend on effect or composition modules"
            };
            match label
                .allowed_dependencies
                .iter()
                .find(|a| a.module == dependency.0)
            {
                Some(allowed) => add(
                    Severity::Note,
                    "dependency",
                    format!(
                        "depends on {dependency} ({dependency_kind}), allowed by its label: {}",
                        allowed.reason
                    ),
                    vec![],
                ),
                None => add(
                    Severity::Violation,
                    "dependency",
                    format!("is {kind} but depends on {dependency} ({dependency_kind}); {rule}"),
                    vec![],
                ),
            }
        }

        for allowed in &label.allowed_dependencies {
            let needed = forbidden_dependencies.iter().any(|d| d.0 == allowed.module);
            if !needed {
                add(
                    Severity::Warning,
                    "unused-allowance",
                    format!(
                        "its label allows a dependency on {} that needs no allowance",
                        allowed.module
                    ),
                    vec![],
                );
            }
        }
    }

    for waiver in active.iter().filter(|w| !w.used) {
        findings.push(Finding {
            severity: Severity::Warning,
            module: Some(waiver.module.clone()),
            rule: "unused-waiver",
            message: format!(
                "has a waiver for {} that approves nothing",
                waiver.rule.name()
            ),
            at: Some(waiver.at.clone()),
            more: 0,
        });
    }

    check_versions(facts, declarations, &mut findings);
    for gap in &facts.gaps {
        findings.push(Finding {
            severity: Severity::Note,
            module: gap.package.as_ref().map(module_of),
            rule: "gap",
            message: gap.reason.clone(),
            at: gap.at.clone(),
            more: 0,
        });
    }

    findings.sort_by(|a, b| {
        (&a.module, a.severity, a.rule, &a.at, &a.message)
            .cmp(&(&b.module, b.severity, b.rule, &b.at, &b.message))
    });
    Report {
        modules: summaries,
        findings,
        declaration_sources: declarations.sources(),
    }
}

/// Reads the directives, reporting those that are not usable waivers.
fn read_directives(
    facts: &ProjectFacts,
    modules: &Modules,
    findings: &mut Vec<Finding>,
) -> Vec<ActiveWaiver> {
    let mut active = Vec::new();
    for directive in &facts.directives {
        let module = module_of(modules, &directive.package);
        let mut refuse = |message: String| {
            findings.push(Finding {
                severity: Severity::Violation,
                module: Some(module.clone()),
                rule: "waiver",
                message,
                at: Some(directive.at.clone()),
                more: 0,
            })
        };
        match (waivers::parse(&directive.text), &directive.covers) {
            (Err(error), _) => refuse(format!("has a malformed waiver: {error}")),
            (Ok(_), None) => refuse(
                "has a waiver that covers no code; put it directly before an item".to_string(),
            ),
            (Ok(waiver), Some(covers)) => active.push(ActiveWaiver {
                module: module.clone(),
                rule: waiver.rule,
                covers: covers.clone(),
                at: directive.at.clone(),
                used: false,
            }),
        }
    }
    active
}

/// Warns where a declaration describes a different version than the build uses.
fn check_versions(facts: &ProjectFacts, declarations: &Declarations, findings: &mut Vec<Finding>) {
    let mut seen = BTreeSet::new();
    for declared in declarations.versions() {
        // The uppermost declaration of a package is the one that speaks for it.
        if !seen.insert(declared.package.clone()) || declared.version == "toolchain" {
            continue;
        }
        if let Some(built) = facts.outside_versions.get(&declared.package)
            && built != &declared.version
        {
            findings.push(Finding {
                severity: Severity::Warning,
                module: None,
                rule: "declaration-version",
                message: format!(
                    "{} declares {} {}, but the build uses {built}",
                    declared.source_label, declared.package, declared.version
                ),
                at: None,
                more: 0,
            });
        }
    }
}

/// The module a package belongs to. Every package the facts name should be
/// in `modules`; one that is not stands as a module of its own.
fn module_of(modules: &Modules, package: &PackageName) -> ModuleName {
    modules
        .module_of(package)
        .cloned()
        .unwrap_or_else(|| ModuleName(package.0.clone()))
}

/// Groups spans by key, keeping keys in order.
fn group<'a, K: Ord>(items: impl Iterator<Item = (K, &'a Span)>) -> BTreeMap<K, Vec<&'a Span>> {
    let mut groups: BTreeMap<K, Vec<&Span>> = BTreeMap::new();
    for (key, span) in items {
        groups.entry(key).or_default().push(span);
    }
    groups
}
