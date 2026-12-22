"""Analysis test for module_srcs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "starlark_test", "target_test")
load("//tools/testing:module_srcs.bzl", "wildcard_shadow_error")

visibility("private")

def _files_impl(env, target):
    files = sorted([file.basename for file in target[DefaultInfo].files.to_list()])
    asserts.equals(env, ["BUILD.bazel", "kept_test.patch", "module_srcs_test.bzl"], files)

module_srcs_files_test = target_test(_files_impl)

def wildcard_shadow_test(name):
    """Declares a test that a target named all, which takes over the package's :all wildcard, is an error naming it."""
    error = wildcard_shadow_error("app", {"kind": "test_suite", "name": "all"})
    starlark_test(
        name = name,
        size = "small",
        mode = "unit",
        checks = [
            expect_contains("a target named all is named", error, "//app:all is a test_suite named all"),
            expect_equal("a package without one passes", wildcard_shadow_error("app", None), ""),
        ],
    )
