//! Runs sst-kinds on the sample project and compares its report with the
//! expected one. The first run builds the driver and the sample, which takes
//! a few minutes; later runs reuse them.

use std::path::Path;
use std::process::Command;

#[test]
fn the_sample_report_matches_the_expected_one() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sample");
    let output = Command::new(env!("CARGO_BIN_EXE_sst-kinds"))
        .arg(&sample)
        .output()
        .expect("sst-kinds runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(1),
        "violations exit with 1; stderr:\n{stderr}"
    );
    let report = String::from_utf8_lossy(&output.stdout);
    let expected =
        std::fs::read_to_string(sample.join("expected-report.txt")).expect("expected report");
    assert_eq!(report, expected);
}
