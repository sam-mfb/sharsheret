//! Stamps a label with the time. Labeled logic, but it depends on the real
//! clock and calls it directly instead of taking a Clock: violations.

use clock::Clock;
use system_clock::SystemClock;

pub fn stamp(label: &str) -> String {
    format!("{label} at {}", SystemClock.now())
}
