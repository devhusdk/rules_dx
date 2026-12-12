use super::cue_package_clause;

#[test]
fn clause_ignores_comments_and_attributes() {
    assert_eq!(cue_package_clause("package app\n"), "app");
    assert_eq!(cue_package_clause("package app // main\n"), "app");
    assert_eq!(
        cue_package_clause("// hi\n@if(prod)\n@extern(embed)\n\npackage app\n"),
        "app"
    );
    assert_eq!(cue_package_clause("x: 1\n"), "");
}
