const PRICES: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/prices.txt"));

#[test]
fn reads_prices() {
    assert_eq!(PRICES, "tea 3\n");
}
