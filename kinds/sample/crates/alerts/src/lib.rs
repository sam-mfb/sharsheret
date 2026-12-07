//! Sends alerts through the network library.

pub fn alert(message: &str) -> bool {
    beacon::send(message) > 0
}
