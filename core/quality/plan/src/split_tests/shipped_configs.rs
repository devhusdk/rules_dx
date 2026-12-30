#[test]
fn selene_embedded_std_is_the_merged_file() {
    let std = core::str::from_utf8(include_bytes!(
        "../../../../../lua/private/quality/lua54.yml"
    ))
    .expect("utf8");
    assert!(!std.lines().any(|line| line.starts_with("base:")));
    assert!(std.contains("lua54"));
}
