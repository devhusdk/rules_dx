#[path = "module_srcs_closure.rs"]
mod closure;

use closure::{Bzl, loads, missing_from_runfiles, resolve};
use std::env;

#[test]
fn rules_dx_source_names_the_checkout() {
    let source = dx_testing::rules_dx_source().unwrap();
    assert!(source.join("MODULE.bazel").is_file(), "{source:?}");
}

#[test]
fn load_parser_follows_multi_line_and_repository_forms() {
    let text = "load(\n    \"@rules_dx//erlang:extensions.bzl\",\n    \"x\",\n)\n# load(\"//no:pe.bzl\")\nload(\":sibling.bzl\", \"y\")\nload(\"@bazel_skylib//lib:paths.bzl\", \"paths\")\n";
    let labels = loads(text);
    assert_eq!(
        labels,
        [
            "@rules_dx//erlang:extensions.bzl",
            ":sibling.bzl",
            "@bazel_skylib//lib:paths.bzl"
        ]
    );
    let resolved: Vec<Option<Bzl>> = labels
        .iter()
        .map(|item| resolve(item, "core/quality").expect("well-formed label"))
        .collect();
    assert_eq!(
        resolved,
        [
            Some(Bzl {
                package: "erlang".into(),
                path: "erlang/extensions.bzl".into()
            }),
            Some(Bzl {
                package: "core/quality".into(),
                path: "core/quality/sibling.bzl".into()
            }),
            None,
        ]
    );
}

#[test]
fn module_srcs_carry_the_load_closure_of_every_shipped_bzl_file() {
    let shipped = dx_testing::read_runfiles(
        &env::var("DX_MODULE_SRCS_STARLARK").expect("DX_MODULE_SRCS_STARLARK is set"),
    );
    let entries: Vec<(Bzl, String)> = shipped
        .lines()
        .filter(|line| !line.is_empty())
        .map(|label| {
            (
                resolve(label, "")
                    .expect("well-formed label")
                    .expect("the query holds //-labels only"),
                "//:module_srcs".to_owned(),
            )
        })
        .collect();
    assert!(!entries.is_empty(), "//:module_srcs ships no .bzl file");
    let report = missing_from_runfiles(entries);
    assert!(
        report.is_empty(),
        "nested consumers load files //:module_srcs lacks; give their package a module_srcs, or list a test package in _MODULE_SRCS_TEST_PACKAGES in //:BUILD.bazel:\n{}",
        report.join("\n")
    );
}
