//! Module srcs test.
#[path = "module_srcs_closure.rs"]
mod closure;

use closure::{Bzl, loads, missing_from_runfiles, resolve};

const DECLARED: &[&str] = &[
    "android/private/packaging/ops/BUILD.bazel",
    "android/private/packaging/ops/src/lib.rs",
    "config/BUILD.bazel",
    "deploy/private/archive.bzl",
    "erlang/private/defs.bzl",
    "erlang/private/toolchain/extensions.bzl",
    "core/wrapper.bzl",
    "qt/private/defs.bzl",
    "core/quality/pipeline.bzl",
    "lua/private/coverage/BUILD.bazel",
    "lua/private/coverage/dx_coverage.lua",
    "lua/private/runtime/launcher.cc",
    "lua/private/tools/luals.bzl",
];

const ENTRY_POINTS: &[&str] = &[
    "//android:defs.bzl",
    "//android:extensions.bzl",
    "//apple:defs.bzl",
    "//cuda:defs.bzl",
    "//cuda:extensions.bzl",
    "//deploy/private:archive.bzl",
    "//deploy/private:defs.bzl",
    "//deploy/private:deployment.bzl",
    "//erlang:defs.bzl",
    "//erlang:extensions.bzl",
    "//qt:defs.bzl",
    "//qt:extensions.bzl",
    "//java:defs.bzl",
    "//kotlin:defs.bzl",
    "//scala:defs.bzl",
    "//lua:defs.bzl",
    "//capnproto:defs.bzl",
    "//flatbuffers:defs.bzl",
    "//thrift:defs.bzl",
    "//api_spec:defs.bzl",
    "//avro:defs.bzl",
    "//rust:defs.bzl",
    "//python:defs.bzl",
    "//cc:defs.bzl",
];

#[test]
fn area_module_srcs_carry_the_sources_nested_consumers_read() {
    for rel in DECLARED {
        let path = dx_testing::resolve_runfiles(rel);
        assert!(path.is_file(), "{rel} is not a file at {path:?}");
    }
}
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
fn area_module_srcs_carry_the_load_closure_of_their_entry_points() {
    let entries = ENTRY_POINTS
        .iter()
        .map(|label| {
            (
                resolve(label, "")
                    .expect("well-formed label")
                    .expect("entry points stay in rules_dx"),
                "ENTRY_POINTS".to_owned(),
            )
        })
        .collect();
    let report = missing_from_runfiles(entries);
    assert!(
        report.is_empty(),
        "nested consumers load files no area module_srcs carries; add their package to //:module_srcs or the area aggregate:\n{}",
        report.join("\n")
    );
}
