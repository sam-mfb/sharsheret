//! Sample priorities for tests. One waiver on `mod examples;` covers this
//! whole file.

use crate::Priority;

pub fn urgent() -> Priority {
    Priority::Urgent
}

pub fn normal() -> Priority {
    Priority::Normal
}
