//! Sends alerts through the network library.

use priority::Priority;

pub fn alert(event: &str) -> bool {
    alert_at(event, Priority::Normal)
}

pub fn alert_at(event: &str, priority: Priority) -> bool {
    let text = alert_message::message(event);
    let text = if priority.is_urgent() { text.to_uppercase() } else { text };
    beacon::send(&text) > 0
}
