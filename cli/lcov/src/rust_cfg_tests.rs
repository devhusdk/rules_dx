use super::compiled_out;

const WINDOWS_ITEM: &str = "fn a() {}\n#[cfg(windows)]\n#[inline]\npub fn b<H, const N: usize>() -> Result<(), H>\nwhere\n    H: Handler,\n{\n    c();\n}\nfn d() {}\n";

fn skipped(cell: &str, predicate: &str) -> bool {
    !compiled_out(cell, &format!("#[cfg({predicate})]\nfn a() {{}}\n")).is_empty()
}

#[test]
fn an_item_for_another_platform_spans_its_attributes_and_body() {
    assert_eq!(compiled_out("linux_x86_64", WINDOWS_ITEM), [(2, 9)]);
    assert_eq!(compiled_out("windows_x86_64", WINDOWS_ITEM), []);
}

#[test]
fn elements_inside_a_body_end_at_their_own_end() {
    let source = "fn a() {\n    #[cfg(windows)]\n    b(1);\n    #[cfg(windows)]\n    {\n        c();\n    }\n    match d {\n        #[cfg(windows)]\n        D::E => f(),\n        D::G => h(),\n    }\n}\n";
    assert_eq!(
        compiled_out("linux_x86_64", source),
        [(2, 3), (4, 7), (9, 10)]
    );
}

#[test]
fn an_inner_attribute_covers_the_rest_of_its_scope() {
    assert_eq!(
        compiled_out("linux_x86_64", "#![cfg(windows)]\nfn a() {}\nfn b() {}\n"),
        [(1, 3)]
    );
    assert_eq!(
        compiled_out(
            "linux_x86_64",
            "mod a {\n    #![cfg(windows)]\n    fn b() {}\n}\nfn c() {}\n"
        ),
        [(2, 3)]
    );
}

#[test]
fn predicates_follow_the_cell() {
    for (cell, off, on) in [
        (
            "linux_x86_64",
            ["windows", "not(unix)", "target_os = \"macos\""],
            ["unix", "not(windows)", "target_arch = \"x86_64\""],
        ),
        (
            "macos_arm64",
            [
                "windows",
                "target_arch = \"x86_64\"",
                "target_os = \"linux\"",
            ],
            [
                "unix",
                "target_arch = \"aarch64\"",
                "target_vendor = \"apple\"",
            ],
        ),
        (
            "windows_arm64",
            [
                "unix",
                "target_family = \"unix\"",
                "any(unix, target_os = \"linux\")",
            ],
            [
                "windows",
                "target_family = \"windows\"",
                "target_vendor = \"pc\"",
            ],
        ),
    ] {
        for predicate in off {
            assert!(skipped(cell, predicate), "{cell} {predicate}");
        }
        for predicate in on {
            assert!(!skipped(cell, predicate), "{cell} {predicate}");
        }
    }
}

#[test]
fn an_unknown_predicate_skips_only_when_the_rest_decides() {
    for (predicate, off) in [
        ("test", false),
        ("feature = \"a\"", false),
        ("not(test)", false),
        ("any(windows, test)", false),
        ("all(unix, test)", false),
        ("all(test, windows)", true),
        ("not(any(test, unix))", true),
    ] {
        assert_eq!(skipped("linux_x86_64", predicate), off, "{predicate}");
    }
}

#[test]
fn nothing_is_skipped_without_a_known_cell_or_valid_rust() {
    assert_eq!(compiled_out("unknown", WINDOWS_ITEM), []);
    assert_eq!(compiled_out("linux_riscv64", WINDOWS_ITEM), []);
    assert_eq!(
        compiled_out("linux_x86_64", "#[cfg(windows)]\nfn a() {"),
        []
    );
}

#[test]
fn other_attributes_skip_nothing() {
    assert_eq!(
        compiled_out(
            "linux_x86_64",
            "#[inline]\n#[cfg_attr(windows, b)]\nfn a() {}\n"
        ),
        []
    );
}

#[test]
fn any_of_the_stacked_attributes_can_compile_an_item_out() {
    for (source, last) in [
        ("#[inline]\n#[cfg(windows)]\nfn a() {}\nfn b() {}\n", 3),
        ("#[inline]\n#[must_use]\n#[cfg(windows)]\nfn a() {}\n", 4),
    ] {
        assert_eq!(
            compiled_out("linux_x86_64", source),
            [(1, last)],
            "{source}"
        );
    }
}
