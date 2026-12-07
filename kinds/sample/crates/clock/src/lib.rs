//! The contract for telling the time.

/// Seconds since some fixed start.
pub trait Clock {
    fn now(&self) -> u64;
}

/// A clock that always says the same time, for tests.
pub struct FixedClock(pub u64);

impl Clock for FixedClock {
    fn now(&self) -> u64 {
        self.0
    }
}
