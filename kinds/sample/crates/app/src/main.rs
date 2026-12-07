//! Wires the real clock into the scheduler. Labeled composition, but it
//! also writes a file itself: a violation.

use schedule::next_run;
use system_clock::SystemClock;

fn main() {
    let due = next_run(&SystemClock, 60);
    let text = report::summary(&[due, tally::total(&["1", "2"])]);
    let _ = stamp::stamp(&text);
    let _ = notes::due(&SystemClock);
    let _ = alerts::alert("ran");
    let _ = std::fs::write("last-run.txt", text);
}
