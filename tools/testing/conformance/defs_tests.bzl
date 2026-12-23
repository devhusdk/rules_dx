"""Tests for the conformance suite definitions."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":defs.bzl", "identical_error", "identical_targets", "quality_config")

visibility("private")

def _checks():
    return [
        expect_equal("string config covers lint", quality_config("haskell", "lint"), "shared"),
        expect_equal("string config covers format", quality_config("haskell", "format"), "shared"),
        expect_equal("per-kind config sets lint", quality_config("scala", "lint"), "shared"),
        expect_equal("per-kind config defaults format", quality_config("scala", "format"), "default"),
        expect_equal("unlisted language uses default", quality_config("go", "lint"), "default"),
        expect_equal("identical_test builds the binary", identical_targets(":hello", {}, {}), [":hello"]),
        expect_equal("identical_test adds the targets of the suite", identical_targets(":hello", {"targets": [":lib"]}, {}), [":hello", ":lib"]),
        expect_equal("identical_test leaves out a binary that does not run", identical_targets(":conformance", {"targets": [":lib"]}, {"build_test": "no binary rule"}), [":lib"]),
        expect_equal("identical_test without a target fails", identical_error({}, [], True), "identical_test needs identical targets, or a pending or not_applicable entry"),
        expect_equal("identical_test without a target may be pending or not applicable", identical_error({}, [], False), ""),
        expect_equal("identical_test with a target passes", identical_error({}, [":hello"], True), ""),
        expect_equal("an unknown identical key fails", identical_error({"tool": []}, [":hello"], True), "identical has unknown key \"tool\""),
    ]

def conformance_defs_tests(name, size):
    """Declares the conformance defs tests."""
    starlark_test(name = name, size = size, mode = "load", checks = _checks())
