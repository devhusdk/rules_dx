pub const GENERATED: &str = env!("GENERATED");

#[cfg(test)]
mod tests {
    #[test]
    fn generated() {
        assert_eq!(super::GENERATED, "yes");
    }
}
