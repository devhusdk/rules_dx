use super::may_have_functions;

#[test]
fn rust_sources_may_have_functions_only_where_one_can_be_compiled_in() {
    for (source, expected) in [
        ("fn a() {}\n", true),
        ("const A: u8 = 0;\n", false),
        ("#[cfg(windows)] fn a() {}\n", false),
        ("make_functions!(a);\n", true),
        ("include!(\"generated.rs\");\n", false),
        ("const A: &str = include_str!(\"a.txt\");\n", false),
    ] {
        assert_eq!(
            may_have_functions("linux_x86_64", "a.rs", source),
            expected,
            "{source}"
        );
    }
}
