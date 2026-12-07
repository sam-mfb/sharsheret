//! No label file. Reads the environment.

pub fn author() -> String {
    std::env::var("USER").unwrap_or_default()
}

pub fn due(clock: &dyn clock_ref::Clock) -> u64 {
    schedule::next_run_dyn(clock, 60)
}

mod clock_ref {
    pub use clock::Clock;
}
