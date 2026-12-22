pub mod email;

pub trait Notifier {
    fn send(&self, message: &str);
}
