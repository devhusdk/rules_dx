"""Tests for the quality configs."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":defs.bzl", "quality_config")

visibility("private")

def _checks():
    return [
        expect_equal("string config covers lint", quality_config("haskell", "lint"), "shared"),
        expect_equal("string config covers format", quality_config("haskell", "format"), "shared"),
        expect_equal("per-kind config sets lint", quality_config("scala", "lint"), "shared"),
        expect_equal("per-kind config defaults format", quality_config("scala", "format"), "default"),
        expect_equal("unlisted language uses default", quality_config("go", "lint"), "default"),
    ]

def conformance_defs_tests(name, size):
    """Declares the conformance defs tests."""
    starlark_test(name = name, size = size, mode = "load", checks = _checks())
