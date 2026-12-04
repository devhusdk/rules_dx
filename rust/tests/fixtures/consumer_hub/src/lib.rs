//! Fixture crate that resolves a hub dependency.

use greeting::greeting;

/// Returns the greeting from the hub crate.
#[inline]
#[must_use]
pub fn message() -> String {
    greeting()
}

#[cfg(test)]
mod tests {
    use super::message;

    #[test]
    fn resolves_the_consumer_hub_crate() {
        assert_eq!(message(), "Hello from the consumer hub");
    }
}
