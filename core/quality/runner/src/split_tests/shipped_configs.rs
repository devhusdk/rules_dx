#[test]
fn selene_embedded_std_is_the_merged_file() {
    let std = core::str::from_utf8(include_bytes!(
        "../../../../../lua/private/quality/lua54.yml"
    ))
    .expect("utf8");
    assert!(!std.lines().any(|line| line.starts_with("base:")));
    assert!(std.contains("lua54"));
}

#[test]
fn pmd_shipped_config_covers_unused_code() {
    let text =
        core::str::from_utf8(include_bytes!("../../../configs/pmd/config.xml")).expect("utf8");
    for rule in [
        "UnusedPrivateMethod",
        "UnusedPrivateField",
        "UnusedLocalVariable",
        "UnusedFormalParameter",
        "UnusedAssignment",
    ] {
        assert!(
            text.contains(&format!("bestpractices.xml/{rule}\"")),
            "{rule}"
        );
    }
}
