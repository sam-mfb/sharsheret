//! The viewer's route tracing (`src/viewer/traces.js`), run under Node.
//! These tests need `node` on the PATH, as the TypeScript grapher's do.

use std::process::Command;

/// Runs `script` under Node with `Traces` loaded and returns what it prints.
fn run(script: &str) -> String {
    let module = concat!(env!("CARGO_MANIFEST_DIR"), "/src/viewer/traces.js");
    let program = format!("const Traces = require({module:?});\n{script}");
    let output = Command::new("node")
        .arg("-e")
        .arg(program)
        .output()
        .expect("node runs");
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("node prints UTF-8")
}

/// A route from supplier `s` wired into program `p`, then injected into
/// `a` and from there into `b`, judged with `role`. Its hops carry no
/// roles of their own except where the script sets them.
const ROUTE: &str = r#"
const route = (role) => ({
  roles: [role],
  origin: { module: "s" },
  hops: [
    { to: { module: "p" }, role: null },
    { to: { module: "a" }, role: null },
    { to: { module: "a" }, role: null },
    { to: { module: "b" }, role: null },
  ],
});
const show = (steps) => console.log(steps.map((s) => `${s.from}>${s.to}:${s.role}`).join(" "));
"#;

#[test]
fn each_step_is_wiring_then_the_route_s_injection() {
    let out = run(&format!(
        "{ROUTE}
show(Traces.stepsOf(route('injects')));
show(Traces.stepsOf(route('adapts')));"
    ));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "s>p:wires p>a:injects a>b:injects",
            "s>p:wires p>a:adapts a>b:adapts"
        ]
    );
}

#[test]
fn a_hop_s_own_moving_role_wins() {
    let out = run(&format!(
        "{ROUTE}
const r = route('injects');
r.hops[3].role = 'adapts';
r.hops[1].role = 'uses';
show(Traces.stepsOf(r));"
    ));
    assert_eq!(out.trim(), "s>p:wires p>a:injects a>b:adapts");
}

#[test]
fn every_shown_step_is_a_real_arrow_and_nothing_stands_in_for_a_missing_one() {
    // The trace is only the route's steps, each named by the role whose
    // arrow the page lights; it has no line of its own to fall back on.
    let out = run(&format!(
        "{ROUTE}
const steps = Traces.shownSteps(route('injects'), new Set());
console.log(JSON.stringify(Object.keys(steps[0]).sort()));
show(steps);"
    ));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            r#"["from","role","to"]"#,
            "s>p:wires p>a:injects a>b:injects"
        ]
    );
}

#[test]
fn hiding_full_injection_leaves_only_the_wiring() {
    let out = run(&format!(
        "{ROUTE}
show(Traces.shownSteps(route('injects'), new Set(['injects'])));"
    ));
    assert_eq!(out.trim(), "s>p:wires");
}

#[test]
fn hiding_adapted_injection_leaves_only_the_wiring() {
    let out = run(&format!(
        "{ROUTE}
show(Traces.shownSteps(route('adapts'), new Set(['adapts'])));"
    ));
    assert_eq!(out.trim(), "s>p:wires");
}

#[test]
fn hiding_one_injection_role_keeps_the_steps_of_the_other() {
    let out = run(&format!(
        "{ROUTE}
const r = route('adapts');
r.hops[1].role = 'injects';
show(Traces.shownSteps(r, new Set(['injects'])));"
    ));
    assert_eq!(out.trim(), "s>p:wires a>b:adapts");
}

#[test]
fn a_step_s_arrow_is_the_one_drawn_from_its_sender_to_its_receiver() {
    // Arrows as the page draws them: both directions between a and b carry
    // full injection, and wires runs from the implementer s to the program p,
    // the reverse of its dependency from p to s.
    let out = run(&format!(
        "{ROUTE}
const arrows = [
  {{ tail: 'b', head: 'a', roles: ['injects'] }},
  {{ tail: 'a', head: 'b', roles: ['injects'] }},
  {{ tail: 'p', head: 's', roles: ['wires'] }},
  {{ tail: 's', head: 'p', roles: ['wires'] }},
  {{ tail: 'a', head: 'b', roles: ['uses'] }},
];
for (const step of Traces.stepsOf(route('injects'))) {{
  const found = arrows.filter((arrow) => Traces.isArrowOf(step, arrow));
  console.log(`${{step.from}}>${{step.to}}:${{step.role}} -> ${{found.map((a) => `${{a.tail}}>${{a.head}}`).join(',') || 'none'}}`);
}}"
    ));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "s>p:wires -> s>p",
            "p>a:injects -> none",
            "a>b:injects -> a>b"
        ]
    );
}
