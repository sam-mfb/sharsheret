pub use store::helper as reexported_helper;
use store::Backups;

pub struct Parts {
    pub backups: Box<dyn Backups>,
}

pub fn consume(parts: &Parts) -> u32 {
    parts.backups.write() + clock::now()
}

pub fn file_name() -> &'static str {
    store::DATABASE_FILE
}

mod inner {
    // `pub`, but other crates cannot reach it through a private module.
    #[allow(unused_imports)]
    pub use store::helper as inner_helper;
}

pub fn make<T: store::Build>(seed: u32) -> T {
    T::build(seed)
}

// What serde's derives generate: the dependency under a local alias.
const _: () = {
    extern crate clock as _clock;
    impl Parts {
        pub fn stamp() -> u32 {
            _clock::now()
        }
    }
};

/// Uses the supplier inside an `async fn`, whose body is a coroutine that
/// captures its arguments.
pub async fn write_later(backups: Box<dyn Backups>) -> u32 {
    backups.write()
}

/// Receives the supplier wrapped in an `Option`, and takes it out through
/// the standard library.
pub fn write_some(backups: Option<Box<dyn Backups>>) -> u32 {
    backups.unwrap().write()
}

/// The same through a type parameter: `Option<B>` to `B`.
pub fn write_generic<B: Backups>(backups: Option<B>) -> u32 {
    backups.unwrap().write()
}

/// Uses a type `clock` re-exports from its own dependency, `tick`.
pub fn first_tick() -> clock::Tick {
    clock::Tick(1)
}

/// Calls a caller's closure with the supplier it was given, through a
/// generic closure type.
pub fn with_backups<F: FnOnce(&dyn Backups) -> u32>(backups: &dyn Backups, f: F) -> u32 {
    f(backups)
}

/// Passes the supplier as a closure's second argument.
pub fn with_count<F: FnOnce(u32, &dyn Backups) -> u32>(backups: &dyn Backups, f: F) -> u32 {
    f(1, backups)
}

/// Uses whatever a caller's factory closure makes.
pub fn build_with<F: FnOnce() -> Box<dyn Backups>>(make: F) -> u32 {
    make().write()
}

/// A provided method a caller calls on the supplier it holds: the value
/// arrives here as `self`, and the call on it is made here.
pub trait Save: Backups {
    fn save(&self) -> u32 {
        self.write()
    }
}

impl<T: Backups + ?Sized> Save for T {}

/// Keeps the supplier it is handed, as an argument of an associated
/// function that does not take `self`.
pub struct Keeper {
    pub backups: Box<dyn Backups>,
}

impl Keeper {
    pub fn new(backups: Box<dyn Backups>) -> Self {
        Keeper { backups }
    }

    pub fn write_kept(&self) -> u32 {
        self.backups.write()
    }
}

/// Ordinary cross-crate impl: `consumer` implements `supplier`'s `Backups`
/// trait for its own type.
pub struct LocalBackups;

impl Backups for LocalBackups {
    fn write(&self) -> u32 {
        0
    }
}

/// Local trait implemented for a foreign type: `consumer` defines `Describe`
/// and implements it for `supplier`'s `OsBackups` (and for `String`).
pub trait Describe {
    fn describe(&self) -> &'static str;
}

impl Describe for store::OsBackups {
    fn describe(&self) -> &'static str {
        "os"
    }
}

impl Describe for String {
    fn describe(&self) -> &'static str {
        "string"
    }
}
