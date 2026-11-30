//! The viewer's delivery logic (`src/viewer/deliveries.js`), run under Node.
//! These tests need `node` on the PATH, as the TypeScript grapher's do.

use std::process::Command;

/// Runs `script` under Node with `Deliveries` loaded and returns what it
/// prints.
fn run(script: &str) -> String {
    let module = concat!(env!("CARGO_MANIFEST_DIR"), "/src/viewer/deliveries.js");
    let program = format!("const Deliveries = require({module:?});\n{script}");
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
/// `a` and from there into `b`, judged with `role`. Its hops carry no roles
/// of their own, so every injection step takes the route's.
const ROUTE: &str = r#"
const route = (role) => ({
  roles: [role],
  origin: { module: "s" },
  hops: [
    { to: { module: "p" }, role: "wires" },
    { to: { module: "a" }, role: null },
    { to: { module: "b" }, role: null },
  ],
});
const show = (steps) => console.log(JSON.stringify({
  lit: steps.lit.map((l) => `${l.from}>${l.to}:${l.role}`),
  lines: steps.lines.map((l) => `${l.from}>${l.to}:${l.role}`),
}));
"#;

#[test]
fn each_injection_step_is_lit_on_its_arrow_or_drawn_as_a_line() {
    let out = run(&format!(
        "{ROUTE}
show(Deliveries.injectionSteps(route('injects'), new Set(), (from, to) => from === 'p' && to === 'a'));"
    ));
    assert_eq!(
        out.trim(),
        r#"{"lit":["p>a:injects"],"lines":["a>b:injects"]}"#
    );
}

#[test]
fn hiding_full_injection_draws_no_line_in_its_place() {
    let out = run(&format!(
        "{ROUTE}
show(Deliveries.injectionSteps(route('injects'), new Set(['injects']), () => false));"
    ));
    assert_eq!(out.trim(), r#"{"lit":[],"lines":[]}"#);
}

#[test]
fn hiding_adapted_injection_draws_no_line_in_its_place() {
    let out = run(&format!(
        "{ROUTE}
show(Deliveries.injectionSteps(route('adapts'), new Set(['adapts']), () => false));"
    ));
    assert_eq!(out.trim(), r#"{"lit":[],"lines":[]}"#);
}

#[test]
fn hiding_one_injection_role_keeps_the_steps_of_the_other() {
    let out = run(&format!(
        "{ROUTE}
const r = route('adapts');
r.hops[1].role = 'injects';
show(Deliveries.injectionSteps(r, new Set(['injects']), () => false));"
    ));
    assert_eq!(out.trim(), r#"{"lit":[],"lines":["a>b:adapts"]}"#);
}
