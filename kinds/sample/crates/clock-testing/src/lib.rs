//! Stand-in clocks for tests. Other modules use it only as a
//! dev-dependency, which the checker does not count.

use clock::Clock;

/// A clock that always says the same time.
pub struct FixedClock(pub u64);

impl Clock for FixedClock {
    fn now(&self) -> u64 {
        self.0
    }
}
