use crate::{ModuleFile, NewAttribute};

const BUILD: &str = r#"load("@rules_dx//csharp:defs.bzl", "csharp_library", "csharp_test")

csharp_library(
    name = "app",
    srcs = ["App.cs"],
    visibility = ["//visibility:public"],
    deps = [":b"],
)

csharp_test(
    name = "app_test",
    srcs = ["AppTest.cs"],
)
"#;

fn added(line: usize, name: &str, text: &str) -> NewAttribute {
    NewAttribute {
        line,
        name: name.to_owned(),
        text: text.to_owned(),
    }
}

#[test]
fn attributes_land_where_buildifier_keeps_them() {
    let file = ModuleFile::parse_build(BUILD).expect("parses");
    let written = file
        .add_attributes(&[
            added(3, "langversion", "\"9.0\""),
            added(3, "defines", "[\"A\"]"),
            added(3, "out", "\"App.Core\""),
            added(10, "nullable", "\"disable\""),
            added(10, "defines", "[\"A\"]"),
        ])
        .expect("edits");
    assert_eq!(
        written,
        r#"load("@rules_dx//csharp:defs.bzl", "csharp_library", "csharp_test")

csharp_library(
    name = "app",
    srcs = ["App.cs"],
    out = "App.Core",
    defines = ["A"],
    langversion = "9.0",
    visibility = ["//visibility:public"],
    deps = [":b"],
)

csharp_test(
    name = "app_test",
    srcs = ["AppTest.cs"],
    defines = ["A"],
    nullable = "disable",
)
"#
    );
}

#[test]
fn attributes_keep_the_line_endings_of_the_file() {
    let text = BUILD.replace('\n', "\r\n");
    let file = ModuleFile::parse_build(&text).expect("parses");
    let written = file
        .add_attributes(&[
            added(3, "langversion", "\"9.0\""),
            added(10, "nullable", "\"disable\""),
        ])
        .expect("edits");
    assert_eq!(
        written.matches("\r\n").count(),
        written.matches('\n').count(),
        "{written:?}"
    );
}

#[test]
fn an_attribute_needs_a_rule_to_stand_in() {
    let file = ModuleFile::parse_build(BUILD).expect("parses");
    let error = file
        .add_attributes(&[added(4, "out", "\"x\"")])
        .expect_err("no rule there");
    assert!(error.to_string().contains("line 4"), "{error}");
}
