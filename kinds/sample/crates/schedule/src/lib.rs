//! When the next run is due. The clock is injected, so this stays logic.

use clock::Clock;

pub fn next_run(clock: &impl Clock, every: u64) -> u64 {
    let now = clock.now();
    now - now % every + every
}

pub fn next_run_dyn(clock: &dyn Clock, every: u64) -> u64 {
    let now = clock.now();
    now - now % every + every
}

pub fn rounded(n: u64) -> u64 {
    mathx::round_up(n, 10)
}
