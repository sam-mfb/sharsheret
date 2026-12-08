use super::*;
use kind_facts::{Call, Directive, Gap, Package, PackageName};
use module_label::{AllowedDependency, ModuleLabel, group};

const DECLARATIONS: &str = r#"
[packages.std]
version = "toolchain"
default = "pure"
[packages.std.paths]
"std::fs" = "effect:io"
"std::time::Instant::now" = "effect:clock"
[packages.http]
version = "1.0.0"
default = "effect:network"
"#;

fn declarations() -> Declarations {
    Declarations::parse(DECLARATIONS, "decl").unwrap()
}

fn m(name: &str) -> ModuleName {
    ModuleName(name.into())
}

fn p(name: &str) -> PackageName {
    PackageName(name.into())
}

/// A function in the named package.
fn f(package: &str, path: &str) -> FunctionId {
    FunctionId {
        package: p(package),
        path: path.into(),
    }
}

fn at(file: &str, lo: usize) -> Span {
    Span {
        file: file.into(),
        lo,
        hi: lo + 5,
        line: lo,
        column: 1,
    }
}

/// A project built up call by call. Labels are keyed by directory.
struct Project {
    facts: ProjectFacts,
    labels: BTreeMap<String, LabelState>,
}

impl Project {
    fn new() -> Self {
        Project {
            facts: ProjectFacts::default(),
            labels: BTreeMap::new(),
        }
    }

    /// A module of one package, in a directory of its own name.
    fn module(self, name: &str, kind: Option<Kind>, deps: &[&str]) -> Self {
        self.package(name, name, deps).label(name, kind)
    }

    fn package(mut self, name: &str, dir: &str, deps: &[&str]) -> Self {
        self.facts.packages.insert(
            p(name),
            Package {
                dir: dir.into(),
                dependencies: deps.iter().map(|d| p(d)).collect(),
            },
        );
        self
    }

    fn label(mut self, dir: &str, kind: Option<Kind>) -> Self {
        if let Some(kind) = kind {
            self.labels.insert(
                dir.into(),
                LabelState::Labeled(ModuleLabel {
                    concern: None,
                    kind,
                    allowed_dependencies: vec![],
                    allow_few_dependents: None,
                }),
            );
        }
        self
    }

    fn allow(mut self, module: &str, dependency: &str) -> Self {
        if let Some(LabelState::Labeled(label)) = self.labels.get_mut(module) {
            label.allowed_dependencies.push(AllowedDependency {
                module: dependency.into(),
                reason: "because".into(),
            });
        }
        self
    }

    fn call(mut self, caller: FunctionId, target: CallTarget, span: Span) -> Self {
        self.facts.calls.push(Call {
            caller_name: caller.path.clone(),
            caller,
            target,
            at: span,
        });
        self
    }

    fn external(self, caller: FunctionId, package: &str, path: &str, span: Span) -> Self {
        self.call(
            caller,
            CallTarget::External {
                package: package.into(),
                path: path.into(),
            },
            span,
        )
    }

    fn project(self, caller: FunctionId, callee: FunctionId, span: Span) -> Self {
        let name = callee.path.clone();
        self.call(
            caller,
            CallTarget::Project {
                function: callee,
                name,
            },
            span,
        )
    }

    fn waiver(mut self, package: &str, text: &str, at: Span, covers: Option<Span>) -> Self {
        self.facts.directives.push(Directive {
            package: p(package),
            text: text.into(),
            at,
            covers,
        });
        self
    }

    fn body(self, package: &str, name: &str, at: Span) -> Self {
        self.logic_body(package, name, at, vec![])
    }

    /// A body with logic at the given places.
    fn logic_body(mut self, package: &str, name: &str, at: Span, logic: Vec<Span>) -> Self {
        self.facts.bodies.push(kind_facts::Body {
            package: p(package),
            name: name.into(),
            at,
            logic,
        });
        self
    }

    fn allow_few_dependents(mut self, module: &str) -> Self {
        if let Some(LabelState::Labeled(label)) = self.labels.get_mut(module) {
            label.allow_few_dependents = Some("for plugins".into());
        }
        self
    }

    fn check(&self) -> Report {
        check(
            &self.facts,
            &group(&self.facts.packages, &self.labels),
            &declarations(),
        )
    }
}

fn rules(report: &Report, module: &str) -> Vec<(Severity, &'static str)> {
    report
        .findings
        .iter()
        .filter(|f| f.module.as_ref().map(|n| n.0.as_str()) == Some(module))
        .map(|f| (f.severity, f.rule))
        .collect()
}

#[test]
fn a_logic_module_with_only_pure_calls_passes() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .body("calc", "calc::sum", at("calc.rs", 0))
        .external(
            f("calc", "sum"),
            "std",
            "std::iter::Iterator::sum",
            at("calc.rs", 1),
        )
        .check();
    assert!(report.findings.is_empty());
    assert_eq!(report.modules[&m("calc")].inferred, Kind::Logic);
}

#[test]
fn a_logic_module_that_performs_an_effect_is_a_violation_per_operation() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .external(f("calc", "a"), "std", "std::fs::read", at("calc.rs", 20))
        .external(f("calc", "b"), "std", "std::fs::read", at("calc.rs", 10))
        .external(
            f("calc", "c"),
            "std",
            "std::time::Instant::now",
            at("calc.rs", 30),
        )
        .check();
    let performs: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|f| f.rule == "performs-effect")
        .collect();
    assert_eq!(performs.len(), 2);
    let read = performs
        .iter()
        .find(|f| f.message.contains("std::fs::read"))
        .unwrap();
    assert_eq!(read.severity, Severity::Violation);
    assert_eq!(
        read.at,
        Some(at("calc.rs", 10)),
        "the first place in source order"
    );
    assert_eq!(read.more, 1);
    assert_eq!(report.modules[&m("calc")].inferred, Kind::Effect);
}

#[test]
fn foreign_calls_are_effects() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .call(
            f("calc", "a"),
            CallTarget::Foreign {
                path: "calc::ffi::strlen".into(),
            },
            at("calc.rs", 1),
        )
        .check();
    assert_eq!(
        rules(&report, "calc"),
        vec![(Severity::Violation, "performs-effect")]
    );
    assert!(report.findings[0].message.contains("(foreign)"));
}

#[test]
fn injected_calls_reach_nothing() {
    let report = Project::new()
        .module("schedule", Some(Kind::Logic), &[])
        .call(f("schedule", "next"), CallTarget::Injected, at("s.rs", 1))
        .check();
    assert!(report.findings.is_empty());
}

#[test]
fn reaching_an_effect_through_another_module_is_found_transitively() {
    // calc -> helpers::a -> helpers::b -> clock (effect, performs)
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &["helpers"])
        .module("helpers", Some(Kind::Logic), &["clock"])
        .module("clock", Some(Kind::Effect), &[])
        .project(f("calc", "run"), f("helpers", "a"), at("calc.rs", 1))
        .project(f("helpers", "a"), f("helpers", "b"), at("h.rs", 1))
        .project(f("helpers", "b"), f("clock", "now"), at("h.rs", 9))
        .external(
            f("clock", "now"),
            "std",
            "std::time::Instant::now",
            at("clock.rs", 1),
        )
        .check();
    let calc = rules(&report, "calc");
    assert_eq!(calc, vec![(Severity::Violation, "reaches-effect")]);
    let finding = report
        .findings
        .iter()
        .find(|f| f.rule == "reaches-effect" && f.module == Some(m("calc")))
        .unwrap();
    assert!(finding.message.contains("calls a in helpers"));
    assert!(finding.message.contains("std::time::Instant::now"));
    // helpers both reaches the effect and depends on an effect module.
    assert_eq!(
        rules(&report, "helpers"),
        vec![
            (Severity::Violation, "dependency"),
            (Severity::Violation, "reaches-effect")
        ]
    );
    assert!(rules(&report, "clock").is_empty());
}

#[test]
fn composition_may_reach_effects_but_not_perform_them() {
    let report = Project::new()
        .module("app", Some(Kind::Composition), &["clock"])
        .module("clock", Some(Kind::Effect), &[])
        .project(f("app", "main"), f("clock", "now"), at("app.rs", 1))
        .external(
            f("clock", "now"),
            "std",
            "std::time::Instant::now",
            at("clock.rs", 1),
        )
        .external(f("app", "main"), "std", "std::fs::write", at("app.rs", 5))
        .check();
    assert_eq!(
        rules(&report, "app"),
        vec![(Severity::Violation, "performs-effect")]
    );
    assert_eq!(report.modules[&m("app")].reaches, 1);
}

#[test]
fn an_effect_module_must_perform_an_effect() {
    let none = Project::new()
        .module("clock", Some(Kind::Effect), &[])
        .check();
    assert_eq!(
        rules(&none, "clock"),
        vec![(Severity::Violation, "performs-no-effect")]
    );

    let unknown = Project::new()
        .module("clock", Some(Kind::Effect), &[])
        .external(
            f("clock", "now"),
            "chrono",
            "chrono::Utc::now",
            at("c.rs", 1),
        )
        .check();
    assert_eq!(
        rules(&unknown, "clock"),
        vec![(Severity::Warning, "performs-no-effect")],
        "undetermined calls are counted in that warning, not listed"
    );
}

#[test]
fn undeclared_packages_are_undetermined_and_grouped_by_package() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .external(f("calc", "a"), "rand", "rand::random", at("c.rs", 5))
        .external(f("calc", "b"), "rand", "rand::thread_rng", at("c.rs", 1))
        .check();
    assert_eq!(
        rules(&report, "calc"),
        vec![(Severity::Warning, "undetermined")]
    );
    assert_eq!(report.findings[0].more, 1);
    assert_eq!(report.modules[&m("calc")].undetermined, 2);
}

#[test]
fn a_waiver_approves_the_effects_it_covers_and_stops_them_spreading() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .module("user", Some(Kind::Logic), &["calc"])
        .external(f("calc", "a"), "std", "std::fs::read", at("c.rs", 12))
        .external(f("calc", "b"), "std", "std::fs::read", at("c.rs", 40))
        .waiver(
            "calc",
            "sst-allow(effect): reads a fixture",
            at("c.rs", 0),
            Some(Span {
                file: "c.rs".into(),
                lo: 10,
                hi: 30,
                line: 2,
                column: 1,
            }),
        )
        .project(f("user", "run"), f("calc", "a"), at("u.rs", 1))
        .check();
    // b's read is not covered.
    let calc = rules(&report, "calc");
    assert_eq!(calc, vec![(Severity::Violation, "performs-effect")]);
    assert_eq!(report.findings[0].at, Some(at("c.rs", 40)));
    assert_eq!(report.modules[&m("calc")].waived, 1);
    // a's effect is waived, so calling a reaches nothing.
    assert!(rules(&report, "user").is_empty());
}

#[test]
fn a_waiver_applies_only_in_its_own_module() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .external(f("calc", "a"), "std", "std::fs::read", at("c.rs", 12))
        .waiver(
            "other",
            "sst-allow(effect): x",
            at("c.rs", 0),
            Some(Span {
                file: "c.rs".into(),
                lo: 0,
                hi: 100,
                line: 1,
                column: 1,
            }),
        )
        .check();
    assert_eq!(
        rules(&report, "calc"),
        vec![(Severity::Violation, "performs-effect")]
    );
    assert_eq!(
        rules(&report, "other"),
        vec![(Severity::Warning, "unused-waiver")]
    );
}

#[test]
fn unusable_waivers_are_violations_and_idle_ones_warnings() {
    let report = Project::new()
        .module("clock", Some(Kind::Effect), &[])
        .external(
            f("clock", "now"),
            "std",
            "std::time::Instant::now",
            at("c.rs", 12),
        )
        .waiver(
            "clock",
            "sst-allow(effect): not needed in an effect module",
            at("c.rs", 0),
            Some(at("c.rs", 10)),
        )
        .waiver(
            "clock",
            "sst-alow(effect): typo",
            at("c.rs", 50),
            Some(at("c.rs", 60)),
        )
        .waiver("clock", "sst-allow(effect): floating", at("c.rs", 70), None)
        .check();
    let mut found = rules(&report, "clock");
    found.sort();
    assert_eq!(
        found,
        vec![
            (Severity::Violation, "waiver"),
            (Severity::Violation, "waiver"),
            (Severity::Warning, "unused-waiver"),
        ]
    );
}

#[test]
fn only_composition_may_depend_on_effect_or_composition_modules() {
    let report = Project::new()
        .module("app", Some(Kind::Composition), &["clock", "sub"])
        .module("sub", Some(Kind::Composition), &["clock"])
        .module("calc", Some(Kind::Logic), &["clock", "sub", "shape"])
        .module("shape", Some(Kind::Contract), &[])
        .module("clock", Some(Kind::Effect), &["db"])
        .module("db", Some(Kind::Effect), &[])
        .external(
            f("clock", "now"),
            "std",
            "std::time::Instant::now",
            at("c.rs", 1),
        )
        .external(f("db", "q"), "std", "std::fs::read", at("d.rs", 1))
        .check();
    assert!(rules(&report, "app").is_empty());
    assert!(rules(&report, "sub").is_empty());
    assert_eq!(
        rules(&report, "calc"),
        vec![
            (Severity::Violation, "dependency"),
            (Severity::Violation, "dependency")
        ]
    );
    assert_eq!(
        rules(&report, "clock"),
        vec![(Severity::Violation, "dependency")]
    );
}

#[test]
fn a_label_can_allow_a_forbidden_dependency_and_unneeded_allowances_are_reported() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &["clock"])
        .module("clock", Some(Kind::Effect), &[])
        .allow("calc", "clock")
        .allow("calc", "shape")
        .external(
            f("clock", "now"),
            "std",
            "std::time::Instant::now",
            at("c.rs", 1),
        )
        .check();
    assert_eq!(
        rules(&report, "calc"),
        vec![
            (Severity::Warning, "unused-allowance"),
            (Severity::Note, "dependency")
        ]
    );
}

#[test]
fn unlabeled_and_invalid_labels_are_reported_with_the_inferred_kind() {
    let mut project = Project::new()
        .module("loose", None, &[])
        .module("broken", None, &[])
        .external(f("loose", "a"), "std", "std::fs::read", at("l.rs", 1));
    project
        .labels
        .insert("broken".into(), LabelState::Invalid("bad kind".into()));
    let report = project.check();
    let loose = report
        .findings
        .iter()
        .find(|f| f.module == Some(m("loose")))
        .unwrap();
    assert_eq!((loose.severity, loose.rule), (Severity::Warning, "label"));
    assert!(loose.message.contains("looks like effect"));
    assert_eq!(
        rules(&report, "broken"),
        vec![(Severity::Violation, "label")]
    );
}

#[test]
fn inferred_kind_is_composition_when_reaching_or_depending_on_effects() {
    let report = Project::new()
        .module("app", None, &["clock"])
        .module("clock", Some(Kind::Effect), &[])
        .external(
            f("clock", "now"),
            "std",
            "std::time::Instant::now",
            at("c.rs", 1),
        )
        .check();
    assert_eq!(report.modules[&m("app")].inferred, Kind::Composition);
}

#[test]
fn declaration_versions_are_compared_with_the_build() {
    let mut project = Project::new();
    project
        .facts
        .outside_versions
        .insert("http".into(), "1.2.0".into());
    project
        .facts
        .outside_versions
        .insert("std".into(), "1.98.1".into());
    let report = project.check();
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].rule, "declaration-version");
    assert!(
        report.findings[0]
            .message
            .contains("declares http 1.0.0, but the build uses 1.2.0")
    );
}

#[test]
fn gaps_are_noted() {
    let mut project = Project::new().module("calc", Some(Kind::Logic), &[]);
    project.facts.gaps.push(Gap {
        package: Some(p("calc")),
        reason: "no body".into(),
        at: None,
    });
    let report = project.check();
    assert_eq!(rules(&report, "calc"), vec![(Severity::Note, "gap")]);
}

#[test]
fn the_report_renders_modules_and_findings() {
    let text = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .external(f("calc", "a"), "std", "std::fs::read", at("calc.rs", 3))
        .check()
        .render();
    assert!(text.contains("calc  logic"));
    assert!(text.contains("(code looks like effect)"));
    assert!(text.contains(
        "violation  calc is logic but performs an effect (io): std::fs::read [performs-effect]"
    ));
    assert!(text.contains("at calc.rs:3:1"));
    assert!(text.contains("1 violations, 0 warnings, 0 notes. Declarations: decl"));
}

#[test]
fn a_module_spanning_packages_is_checked_as_one() {
    // The facts module holds three packages; only its driver performs.
    let report = Project::new()
        .package("facts", "facts", &["records", "calc"])
        .package("records", "facts/records", &[])
        .package("driver", "facts/driver", &["records"])
        .label("facts", Some(Kind::Effect))
        .module("calc", Some(Kind::Logic), &[])
        .module("user", Some(Kind::Logic), &["records"])
        .external(
            f("driver", "main"),
            "std",
            "std::fs::write",
            at("facts/driver/main.rs", 1),
        )
        .project(
            f("facts", "run"),
            f("records", "read"),
            at("facts/lib.rs", 1),
        )
        .project(
            f("records", "read"),
            f("driver", "main"),
            at("facts/records/lib.rs", 1),
        )
        .project(f("user", "go"), f("records", "read"), at("user.rs", 1))
        .check();
    let facts = &report.modules[&m("facts")];
    assert_eq!(facts.packages, vec![p("driver"), p("facts"), p("records")]);
    assert_eq!(
        (facts.performs, facts.reaches),
        (1, 0),
        "calls between its own packages reach nothing"
    );
    assert!(rules(&report, "facts").is_empty());
    assert!(rules(&report, "calc").is_empty());
    // A logic module using any package of an effect module breaks both rules.
    assert_eq!(
        rules(&report, "user"),
        vec![
            (Severity::Violation, "dependency"),
            (Severity::Violation, "reaches-effect")
        ]
    );
    assert!(report.render().contains("packages: driver, facts, records"));
}

/// A contract `shape` that `a` and `b` depend on, so it has enough dependents.
fn with_contract(deps: &[&str]) -> Project {
    Project::new()
        .module("shape", Some(Kind::Contract), deps)
        .module("a", Some(Kind::Logic), &["shape"])
        .module("b", Some(Kind::Logic), &["shape"])
}

#[test]
fn a_contract_with_only_declarations_passes_and_is_inferred_as_contract() {
    let report = with_contract(&[]).check();
    assert!(rules(&report, "shape").is_empty());
    assert_eq!(report.modules[&m("shape")].inferred, Kind::Contract);
}

#[test]
fn a_contract_may_hold_bodies_only_where_a_logic_waiver_covers_them() {
    let report = with_contract(&[])
        .body("shape", "shape::Area::of", at("s.rs", 10))
        .body("shape", "<impl Display for Area>", at("s.rs", 40))
        .waiver(
            "shape",
            "sst-allow(logic): A stand-in for tests.",
            at("s.rs", 30),
            Some(Span {
                hi: 60,
                ..at("s.rs", 35)
            }),
        )
        .check();
    assert_eq!(
        rules(&report, "shape"),
        vec![(Severity::Violation, "contract-code")]
    );
    let code = &report.findings[0];
    assert!(code.message.ends_with("holds code: shape::Area::of"));
    assert_eq!(code.at, Some(at("s.rs", 10)));
    let summary = &report.modules[&m("shape")];
    assert_eq!((summary.code, summary.code_waived), (1, 1));
    assert_eq!(summary.inferred, Kind::Logic);
}

#[test]
fn a_contract_whose_only_bodies_are_waived_is_inferred_as_contract() {
    let report = with_contract(&[])
        .body("shape", "shape::f", at("s.rs", 10))
        .waiver(
            "shape",
            "sst-allow(logic): x",
            at("s.rs", 0),
            Some(Span {
                hi: 20,
                ..at("s.rs", 5)
            }),
        )
        .check();
    assert!(rules(&report, "shape").is_empty());
    assert_eq!(report.modules[&m("shape")].inferred, Kind::Contract);
}

#[test]
fn a_logic_waiver_in_a_logic_module_approves_nothing() {
    let report = Project::new()
        .module("calc", Some(Kind::Logic), &[])
        .body("calc", "calc::f", at("c.rs", 10))
        .waiver(
            "calc",
            "sst-allow(logic): x",
            at("c.rs", 0),
            Some(Span {
                hi: 20,
                ..at("c.rs", 5)
            }),
        )
        .check();
    assert_eq!(
        rules(&report, "calc"),
        vec![(Severity::Warning, "unused-waiver")]
    );
    assert!(report.findings[0].message.contains("a waiver for logic"));
    assert_eq!(report.modules[&m("calc")].code_waived, 0);
}

#[test]
fn a_contract_depends_only_on_contracts_unless_its_label_allows_more() {
    let report = with_contract(&["units", "calc", "io"])
        .module("units", Some(Kind::Contract), &[])
        .module("calc", Some(Kind::Logic), &[])
        .module("io", Some(Kind::Effect), &[])
        .allow("shape", "io")
        .check();
    let mut found: Vec<(Severity, &str, &str)> = report
        .findings
        .iter()
        .filter(|f| f.module == Some(m("shape")))
        .map(|f| (f.severity, f.rule, f.message.as_str()))
        .collect();
    found.sort();
    assert_eq!(
        found,
        vec![
            (
                Severity::Violation,
                "dependency",
                "is contract but depends on calc (logic); a contract may depend only on other contracts"
            ),
            (
                Severity::Note,
                "dependency",
                "depends on io (effect), allowed by its label: because"
            ),
        ]
    );
}

#[test]
fn a_contract_with_fewer_than_two_dependents_is_a_warning_its_label_can_allow() {
    let report = Project::new()
        .module("lonely", Some(Kind::Contract), &[])
        .module("single", Some(Kind::Contract), &[])
        .module("plugin", Some(Kind::Contract), &[])
        .allow_few_dependents("plugin")
        .module("pair", Some(Kind::Contract), &[])
        .allow_few_dependents("pair")
        .module("calc", Some(Kind::Logic), &[])
        .allow_few_dependents("calc")
        .module("a", Some(Kind::Composition), &["single", "pair"])
        .module("b", Some(Kind::Composition), &["pair"])
        .check();
    let message = |module: &str| -> Vec<(Severity, &str, &str)> {
        report
            .findings
            .iter()
            .filter(|f| f.module == Some(m(module)))
            .map(|f| (f.severity, f.rule, f.message.as_str()))
            .collect()
    };
    assert_eq!(
        message("lonely"),
        vec![(
            Severity::Warning,
            "contract-dependents",
            "is contract but no other module depends on it; a contract stands between at least two modules"
        )]
    );
    assert_eq!(
        message("single"),
        vec![(
            Severity::Warning,
            "contract-dependents",
            "is contract but only one other module depends on it; a contract stands between at least two modules"
        )]
    );
    assert_eq!(
        message("plugin"),
        vec![(
            Severity::Note,
            "contract-dependents",
            "is contract and no other module depends on it, allowed by its label: for plugins"
        )]
    );
    assert_eq!(
        rules(&report, "pair"),
        vec![(Severity::Warning, "unused-allowance")]
    );
    assert_eq!(
        rules(&report, "calc"),
        vec![(Severity::Warning, "unused-allowance")]
    );
}

#[test]
fn the_report_shows_bodies_for_contracts_only() {
    let text = with_contract(&[])
        .body("shape", "shape::f", at("s.rs", 1))
        .body("a", "a::f", at("a.rs", 1))
        .check()
        .render();
    assert!(text.contains("undetermined 0, code 1 (waived 0)  (code looks like logic)"));
    assert!(!text.contains("code 0"));
}

fn with_composition() -> Project {
    Project::new().module("app", Some(Kind::Composition), &[])
}

#[test]
fn a_composition_body_that_only_wires_passes() {
    let report = with_composition()
        .body("app", "app::main", at("main.rs", 10))
        .check();
    assert!(rules(&report, "app").is_empty());
    let summary = &report.modules[&m("app")];
    assert_eq!((summary.logic, summary.logic_waived), (0, 0));
}

#[test]
fn a_composition_body_with_logic_is_one_violation_at_its_first_place_of_logic() {
    let report = with_composition()
        .logic_body(
            "app",
            "app::main",
            at("main.rs", 10),
            vec![at("main.rs", 20), at("main.rs", 30)],
        )
        .body("app", "app::wire", at("main.rs", 50))
        .check();
    assert_eq!(
        rules(&report, "app"),
        vec![(Severity::Violation, "composition-logic")]
    );
    let finding = &report.findings[0];
    assert!(finding.message.contains("app::main does more than wire"));
    assert_eq!(
        (finding.at.clone(), finding.more),
        (Some(at("main.rs", 20)), 1)
    );
    assert_eq!(report.modules[&m("app")].logic, 1);
}

#[test]
fn a_logic_waiver_approves_a_composition_body_with_logic() {
    let report = with_composition()
        .logic_body(
            "app",
            "app::main",
            at("main.rs", 10),
            vec![at("main.rs", 20)],
        )
        .waiver(
            "app",
            "sst-allow(logic): Picks the store from the command line.",
            at("main.rs", 0),
            Some(Span {
                hi: 40,
                ..at("main.rs", 5)
            }),
        )
        .check();
    assert!(rules(&report, "app").is_empty());
    let summary = &report.modules[&m("app")];
    assert_eq!((summary.logic, summary.logic_waived), (0, 1));
}

#[test]
fn a_logic_waiver_on_a_composition_body_that_only_wires_approves_nothing() {
    let report = with_composition()
        .body("app", "app::main", at("main.rs", 10))
        .waiver(
            "app",
            "sst-allow(logic): x",
            at("main.rs", 0),
            Some(Span {
                hi: 40,
                ..at("main.rs", 5)
            }),
        )
        .check();
    assert_eq!(
        rules(&report, "app"),
        vec![(Severity::Warning, "unused-waiver")]
    );
}
