#[cfg(test)]
mod tests {
    #[test]
    fn greets_by_name() {
        assert_eq!(checks_library::greet("world"), "hello world");
    }
}
