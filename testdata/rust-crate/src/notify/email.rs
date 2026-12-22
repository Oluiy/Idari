use super::Notifier;
use crate::util::trim;

pub struct Email {
    to: String,
}

impl Email {
    pub fn new(to: &str) -> Self {
        Email { to: trim(to) }
    }
}

impl Notifier for Email {
    fn send(&self, message: &str) {
        println!("to {}: {message}", self.to);
    }
}
