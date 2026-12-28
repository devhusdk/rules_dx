pub const PRICES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/prices.txt"));

#[cfg(test)]
mod tests {
    #[test]
    fn reads_prices() {
        assert_eq!(super::PRICES, "tea 3\n");
    }
}
