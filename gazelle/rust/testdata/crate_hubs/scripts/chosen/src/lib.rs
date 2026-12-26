pub fn text(value: &str) -> String {
    serde_json::to_string(value).unwrap()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    #[test]
    fn quotes() {
        assert!(matches!(serde_json::from_str(&super::text("a")), Ok(Value::String(_))));
    }
}
