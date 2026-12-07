//! Sends alerts through the network library.

pub fn alert(event: &str) -> bool {
    beacon::send(&alert_message::message(event)) > 0
}
