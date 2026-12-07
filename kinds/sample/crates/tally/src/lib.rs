//! Adds up counts. Labeled logic. Its explicit panics are waived, except one.

// sst-allow(effect): The counts come from a parser that guarantees digits.
pub fn total(counts: &[&str]) -> u64 {
    counts.iter().map(|c| c.parse::<u64>().unwrap()).sum()
}

#[inline]
// sst-allow(effect): Callers check the list is not empty first.
pub fn first(counts: &[u64]) -> u64 {
    *counts.first().expect("not empty")
}

pub fn last(counts: &[u64]) -> u64 {
    *counts.last().unwrap()
}

pub fn average(counts: &[u64]) -> u64 {
    // sst-allow(effect): This waiver is inside a body, so it covers nothing.
    let sum: u64 = counts.iter().sum();
    sum / counts.len() as u64
}

// sst-allow(effect): Nothing here needs it.
pub fn double(n: u64) -> u64 {
    n * 2
}

// sst-alow(effect): A misspelled waiver.
pub fn half(n: u64) -> u64 {
    n / 2
}
