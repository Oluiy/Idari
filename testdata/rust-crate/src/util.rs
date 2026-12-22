pub fn shout(text: &str) -> String {
    text.to_uppercase()
}

pub fn trim(text: &str) -> String {
    text.trim().to_string()
}

pub fn never_called() -> u8 {
    0
}
