mod notify;
mod util;

use crate::notify::email::Email;
use crate::notify::Notifier;

fn main() {
    let sender = Email::new("ops@example.com");
    sender.send(&util::shout("deploy finished"));
}
