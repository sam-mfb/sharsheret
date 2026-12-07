//! Stands in for a third-party library nobody has declared.
pub fn round_up(n: u64, to: u64) -> u64 {
    n.div_ceil(to) * to
}
