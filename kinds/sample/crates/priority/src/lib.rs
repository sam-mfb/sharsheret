//! How urgent an alert is. Labeled contract, but it holds a method, depends
//! on a logic module and has only one dependent.

// sst-allow(logic): Sample priorities for tests, in a file of their own.
pub mod examples;

/// The derived impls are written by the compiler, so they are not code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Normal,
    Urgent,
}

impl Priority {
    pub fn is_urgent(self) -> bool {
        self == Priority::Urgent
    }
}
