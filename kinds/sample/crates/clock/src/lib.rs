//! The contract for telling the time. Stand-ins for tests live in
//! `clock-testing`, so this holds declarations only.

/// Seconds since some fixed start.
pub trait Clock {
    fn now(&self) -> u64;
}
