mod client;

#[test]
fn api() {
    assert_eq!(client::get(), 1);
}
