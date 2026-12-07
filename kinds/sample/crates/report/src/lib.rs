//! Formats a summary. Labeled logic, but it prints: a violation.

pub fn summary(runs: &[u64]) -> String {
    let text = format!("{} runs", runs.len());
    println!("{text}");
    text
}
