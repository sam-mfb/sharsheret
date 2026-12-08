//! Wires the real clock into the scheduler. Labeled composition, but it
//! also writes a file itself, and `main` chooses an alert with a branch:
//! two violations. `quiet` chooses with a branch too, under a waiver.

use schedule::next_run;
use system_clock::SystemClock;

fn main() {
    let due = next_run(&SystemClock, 60);
    let text = report::summary(&[due, tally::total(&["1", "2"])]);
    let _ = stamp::stamp(&text);
    let _ = notes::due(&SystemClock);
    let _ = alerts::alert(if due > 0 { "ran" } else { "late" });
    let _ = quiet(true);
    let _ = std::fs::write("last-run.txt", text);
}

// sst-allow(logic): Whether to alert is configuration, chosen here.
fn quiet(alerts_on: bool) -> bool {
    if alerts_on { false } else { alerts::alert("quiet") }
}
