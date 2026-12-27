//! Greetings.

/// Return a greeting for `name` and its length.
#[must_use]
pub fn greet(name: &str) -> String {
    let mut length = itoa::Buffer::new();
    format!("Hello, {name}! ({})", length.format(name.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets() {
        assert_eq!(greet("world"), "Hello, world! (5)");
    }
}
