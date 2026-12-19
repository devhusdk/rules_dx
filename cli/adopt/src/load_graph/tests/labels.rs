use crate::load_graph::labels::main_repo_label;

#[test]
fn main_repo_label_reads_every_label_form() {
    let names = vec!["self".to_owned()];
    for (label, expected) in [
        ("//p:n", "//p:n"),
        ("//p", "//p:p"),
        ("//:n", "//:n"),
        ("@//p:n", "//p:n"),
        ("@self//p:n", "//p:n"),
        ("@@self//p:n", "//p:n"),
        ("@self", "//:self"),
    ] {
        assert_eq!(
            main_repo_label(label, &names).as_deref(),
            Some(expected),
            "{label}"
        );
    }
    for other in ["@r//p:n", "@@r+//p:n", "@r", "//p:", "@r:n", ":n", ":", ""] {
        assert_eq!(main_repo_label(other, &names), None, "{other}");
    }
}
