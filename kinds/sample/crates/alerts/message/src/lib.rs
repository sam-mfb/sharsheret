//! Builds the text of an alert. Part of the alerts module: it has no label
//! file of its own.

pub fn message(event: &str) -> String {
    format!("alert: {event}")
}
