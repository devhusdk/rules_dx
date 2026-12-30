use crate::load_graph::build_files::{ForeignLabels, build_file_labels};
use alloc::collections::BTreeSet;
use dx_test_scratch::write;

#[test]
fn build_file_labels_keep_the_labels_of_other_repos() {
    let scratch = dx_test_scratch::tempdir("dx-load-names-only-");
    let root = scratch.path();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\", repo_name = \"alias\")\nregister_toolchains(*TCS)\next = use_extension(EXT, \"x\")\ninclude(\"//deps:gone.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"@alias//lib:defs.bzl\", \"x\")\nload(\"@demo//lib:defs.bzl\", \"w\")\nload(\"//lib:defs.bzl\", \"v\")\nload(\"@other//:defs.bzl\", \"y\")\n\nx(deps = [\"@demo//lib\", \"//lib\", \"@third//:lib\"])\n",
    )
    .unwrap();
    write(root, "lib/BUILD", "load(\"@more//:defs.bzl\", \"z\")\n").unwrap();
    assert_eq!(
        build_file_labels(&crate::SourceTree::changing(root)).unwrap(),
        ForeignLabels {
            browsers: BTreeSet::new(),
            loads: BTreeSet::from([
                "@more//:defs.bzl".to_owned(),
                "@other//:defs.bzl".to_owned(),
            ]),
            named: BTreeSet::from(["@third//:lib".to_owned()]),
        }
    );
}

#[test]
fn parse_errors_name_the_file() {
    let scratch = dx_test_scratch::tempdir("dx-load-build-error-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "app/BUILD.bazel", "load(\"//:defs.bzl\"\n").unwrap();
    let error = build_file_labels(&crate::SourceTree::changing(root)).expect_err("parse error");
    let place = error.location().expect("BUILD location");
    assert_eq!(place.file(), "app/BUILD.bazel");
    assert!(place.line().is_some(), "{place:?}");
    assert!(error.message().starts_with("app/BUILD.bazel: "), "{error}");
    write(root, "MODULE.bazel", "module(name = \n").unwrap();
    let module_error =
        build_file_labels(&crate::SourceTree::changing(root)).expect_err("module parse error");
    assert!(
        module_error.message().starts_with("MODULE.bazel: "),
        "{module_error}"
    );
    let module_place = module_error.location().expect("module location");
    assert_eq!(module_place.file(), "MODULE.bazel");
    assert!(module_place.line().is_some(), "{module_place:?}");
}
