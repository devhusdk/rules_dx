use crate::resolve::{BazelPackages, FakeQuery, QueryResult, languages_in_scope};
use dx_testing::cli::{graph_rule_from as rule, strings};
use std::path::Path;

fn repository() -> Vec<String> {
    vec![
        rule(
            "//app:lib",
            "@@rules_dx+//rust/private:defs.bzl%rust_library",
            &[],
        ),
        rule(
            "//app:made_by_a_macro",
            "@@rules_go+//go/private/rules:binary.bzl%go_binary",
            &["//app:main.go"],
        ),
        rule("//app:files", "filegroup", &["//app:stray.py"]),
        rule("//app:own", "//tools:own.bzl%own_rule", &[]),
        rule("//docs:tool", "alias", &["//docs:next"]),
        rule("//docs:next", "alias", &["//py:tool", "@pypi//x"]),
        rule(
            "//py:tool",
            "@@rules_dx+//python/private:defs.bzl%py_binary",
            &[],
        ),
        rule("//suites:all_tests", "test_suite", &["//java:unit_test"]),
        rule(
            "//java:unit_test",
            "@@rules_dx+//java/private:defs.bzl%java_test",
            &["//app:lib"],
        ),
    ]
}

#[test]
fn a_scope_has_the_languages_of_its_rules() {
    let everything = &["go", "java", "python", "rust"][..];
    let cases: [(&[&str], &[&str], &[&str]); 11] = [
        (&[], &[], everything),
        (&["//..."], &[], everything),
        (&["//..."], &["//app/..."], &["java", "python"]),
        (&["//app/..."], &[], &["go", "rust"]),
        (&["//app/..."], &["//app:lib"], &["go"]),
        (&["//app:made_by_a_macro"], &[], &["go"]),
        (&["//app:files", "//app:own"], &[], &[]),
        (&["//docs:tool"], &[], &["python"]),
        (&["//docs:all"], &["//docs:tool", "//docs:next"], &[]),
        (&["//suites:all_tests"], &[], &["java"]),
        (&["//docs:tool", "//suites:all"], &[], &["java", "python"]),
    ];
    for (targets, excluded, want) in cases {
        let found = languages_in_scope(
            &strings(targets),
            &strings(excluded),
            Path::new("/w"),
            &BazelPackages::new(&repository()),
            &[],
        )
        .expect("languages");
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            want,
            "{targets:?} without {excluded:?}"
        );
    }
}

fn upstream(class_key: &str, srcs: &serde_json::Value) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": "//app:lib",
        "ruleClass": class_key.rsplit('%').next(),
        "ruleClassKey": class_key,
        "attribute": [srcs],
    }})
    .to_string()
}

#[test]
fn an_upstream_rule_has_the_language_that_lists_its_file() {
    let list = |srcs: &[&str]| serde_json::json!({"name": "srcs", "stringListValue": srcs});
    let select = serde_json::json!({"name": "srcs", "selectorList": {"elements": [
        {"entries": [{"stringListValue": ["//app:App.vue"]}]},
    ]}});
    let js_library = "@@aspect_rules_js+//js/private:js_library.bzl%js_library";
    let android_library = "@@rules_android+//rules/android_library:rule.bzl%android_library";
    let none = list(&[]);
    for (class_key, srcs, want) in [
        (
            "@@rules_cuda+//cuda/private:rules/cuda_library.bzl%cuda_library",
            &none,
            &["cuda"][..],
        ),
        (
            "@@rules_d+//d/private/rules:library.bzl%d_library",
            &none,
            &["d"],
        ),
        (
            "@@rules_fortran+//fortran/private:fortran_library.bzl%fortran_library",
            &none,
            &["fortran"],
        ),
        (
            "@@rules_haskell+//haskell:defs.bzl%_haskell_library",
            &none,
            &["haskell"],
        ),
        (
            "@@rules_julia+//julia/private:julia.bzl%julia_library",
            &none,
            &["julia"],
        ),
        (
            "@@rules_perl+//perl/private:perl.bzl%perl_library",
            &none,
            &["perl"],
        ),
        (
            "@@+dx_pins+rules_perl//perl/private:perl.bzl%perl_library",
            &none,
            &["perl"],
        ),
        (
            "@@rules_dx++dx_pins+rules_perl//perl/private:perl.bzl%perl_library",
            &none,
            &["perl"],
        ),
        (
            "@@rules_powershell+//powershell/private:powershell.bzl%pwsh_library",
            &none,
            &["powershell"],
        ),
        (
            "@@rules_ruby+//ruby/private:library.bzl%rb_library",
            &none,
            &["ruby"],
        ),
        (
            "@@rules_rs++rules_rust+rules_rust//rust/private:rust.bzl%rust_library",
            &none,
            &["rust"],
        ),
        (
            "@@rules_zig+//zig/private:zig_library.bzl%zig_library",
            &none,
            &["zig"],
        ),
        (
            "@@rules_kotlin+//kotlin/internal/jvm:kt_android_library.bzl%kt_android_library",
            &none,
            &["kotlin"],
        ),
        ("//perl/private:perl.bzl%perl_library", &none, &[]),
        (js_library, &list(&["//app:main.js"]), &["javascript"]),
        (
            js_library,
            &list(&["//app:App.vue"]),
            &["javascript", "vue"],
        ),
        (js_library, &select, &["javascript", "vue"]),
        (android_library, &none, &["android"]),
        (
            android_library,
            &list(&["//app:Main.java"]),
            &["android", "java"],
        ),
    ] {
        for targets in [&[][..], &["//app:lib"]] {
            let found = languages_in_scope(
                &strings(targets),
                &[],
                Path::new("/w"),
                &BazelPackages::new(&[upstream(class_key, srcs)]),
                &[],
            )
            .expect("languages");
            assert_eq!(
                found.into_iter().collect::<Vec<_>>(),
                want,
                "{class_key} with {srcs} in {targets:?}"
            );
        }
    }
}

#[test]
fn an_unreadable_part_of_the_scope_is_an_error_and_not_a_missing_language() {
    let broken = "ERROR: error loading package 'broken': bad syntax\n";
    let elsewhere = "ERROR: error loading package '@@other//x': bad syntax\n";
    let nothing = "ERROR: Skipping '//...': no targets found beneath ''\n";
    let all_broken = format!("{broken}{nothing}");
    let coloured_nothing = FakeQuery::coloured(nothing);
    let coloured_broken = FakeQuery::coloured(&all_broken);
    let cases = [
        (0, "", &[][..], true),
        (3, coloured_nothing.as_str(), &[], true),
        (3, coloured_broken.as_str(), &[], false),
        (3, coloured_broken.as_str(), &["//broken/..."], true),
        (3, nothing, &[], true),
        (3, all_broken.as_str(), &[], false),
        (3, all_broken.as_str(), &["//broken/..."], true),
        (2, "ERROR: bad flag\n", &[], false),
        (3, broken, &[], false),
        (3, broken, &["//broken/..."], true),
        (3, elsewhere, &["//broken/..."], false),
    ];
    for (code, stderr, excluded, readable) in cases {
        for targets in [&["//..."][..], &["//app/..."]] {
            let query = FakeQuery::new(vec![QueryResult {
                code: Some(code),
                ..FakeQuery::failed(stderr)
            }]);
            let found = languages_in_scope(
                &strings(targets),
                &strings(excluded),
                Path::new("/w"),
                &query,
                &[],
            );
            assert_eq!(
                found.is_ok(),
                readable,
                "{targets:?} without {excluded:?}, exit {code}: {found:?}"
            );
        }
    }
}
