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
/// `a` and from there into `b`, judged with `role`. Each hop's link says
/// how it joins its modules, as the page data gives it. The hops carry no
/// roles of their own except where the script sets them.
const ROUTE: &str = r#"
const route = (role) => ({
  roles: [role],
  origin: { module: "s" },
  hops: [
    { to: { module: "p" }, role: null, link: "receiver_uses_sender" },
    { to: { module: "a" }, role: null, link: "sender_uses_receiver" },
    { to: { module: "a" }, role: null, link: "same_module" },
    { to: { module: "b" }, role: null, link: "sender_uses_receiver" },
  ],
});
const show = (steps) => console.log(steps.map((s) => `${s.from}>${s.to}:${s.role}`).join(" "));
"#;

#[test]
fn each_step_is_wiring_then_an_unchanged_pass_on() {
    // An adapted injection with no hop marked adapted: no step is guessed
    // to be the adapting one, as in map-builder.
    let out = run(&format!(
        "{ROUTE}
show(Traces.stepsOf(route('injects')));
show(Traces.stepsOf(route('adapts')));"
    ));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "s>p:wires p>a:injects a>b:injects",
            "s>p:wires p>a:injects a>b:injects"
        ]
    );
}

#[test]
fn only_the_hop_marked_adapted_is_the_adapting_step() {
    let out = run(&format!(
        "{ROUTE}
const r = route('adapts');
r.hops[3].role = 'adapts';
show(Traces.stepsOf(r));"
    ));
    assert_eq!(out.trim(), "s>p:wires p>a:injects a>b:adapts");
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
fn hiding_adapted_injection_leaves_the_wiring_and_the_unchanged_pass_on() {
    let out = run(&format!(
        "{ROUTE}
const r = route('adapts');
r.hops[3].role = 'adapts';
show(Traces.shownSteps(r, new Set(['adapts'])));"
    ));
    assert_eq!(out.trim(), "s>p:wires p>a:injects");
}

#[test]
fn hiding_one_injection_role_keeps_the_steps_of_the_other() {
    let out = run(&format!(
        "{ROUTE}
const r = route('adapts');
r.hops[3].role = 'adapts';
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

#[test]
fn a_route_starting_at_the_implementer_wires_its_first_step() {
    // Program p builds its own implementation and hands it to a, which passes
    // it unchanged to b: the first handoff is wires (even though p calls a),
    // and only the later pass-on is full injection. A route judged adapted
    // injection with no hop marked adapted is the same.
    let out = run(&format!(
        "{ROUTE}
const fromBuilder = (role) => {{
  const r = route(role);
  r.origin = {{ module: 'p' }};
  r.hops = r.hops.slice(1);
  return r;
}};
show(Traces.stepsOf(fromBuilder('injects')));
show(Traces.stepsOf(fromBuilder('wires')));
show(Traces.stepsOf(fromBuilder('adapts')));"
    ));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "p>a:wires a>b:injects",
            "p>a:wires",
            "p>a:wires a>b:injects",
        ]
    );
}

#[test]
fn a_later_step_where_the_receiver_uses_the_sender_is_not_traced() {
    // Only the route's first step can be wiring. map-builder gives a later
    // step of this kind no role, so it has no arrow to light.
    let out = run(&format!(
        "{ROUTE}
const r = route('injects');
r.hops[3].link = 'receiver_uses_sender';
show(Traces.stepsOf(r));"
    ));
    assert_eq!(out.trim(), "s>p:wires p>a:injects");
}

#[test]
fn a_hop_from_outside_the_project_is_not_a_step_and_does_not_use_up_the_first() {
    // The value comes into s from outside first; the step into p is still
    // the route's first step along a dependency, so it is wiring.
    let out = run(&format!(
        "{ROUTE}
const r = route('injects');
r.origin = {{ module: null }};
r.hops.unshift({{ to: {{ module: 's' }}, role: null, link: 'from_outside' }});
show(Traces.stepsOf(r));"
    ));
    assert_eq!(out.trim(), "s>p:wires p>a:injects a>b:injects");
}

#[test]
fn a_route_judged_wires_alone_traces_only_its_wiring_step() {
    let out = run(&format!(
        "{ROUTE}
show(Traces.stepsOf(route('wires')));"
    ));
    assert_eq!(out.trim(), "s>p:wires");
}

#[test]
fn a_step_into_a_method_s_receiver_is_not_traced() {
    // b's code calls a method on the value: use, not a hand-off.
    let out = run(&format!(
        "{ROUTE}
const r = route('injects');
r.hops[3].receiver = true;
r.hops[3].role = 'injects';
show(Traces.stepsOf(r));"
    ));
    assert_eq!(out.trim(), "s>p:wires p>a:injects");
}
