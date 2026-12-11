#[cfg(test)]
mod tests {
    fn greeting(name: Option<&str>) -> String {
        format!("hello {}", name.unwrap_or("world"))
    }

    #[test]
    fn greets_the_world_by_default() {
        assert_eq!(greeting(None), "hello world");
    }
}
