pub use serde_json::Value;

#[cfg(test)]
mod tests {
    use serde_json::Value;

    #[test]
    fn is_null() {
        assert!(Value::Null.is_null());
    }
}
