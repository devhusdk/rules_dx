"""Unit tests for the Scala versions wartremover is pinned for."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//scala/private/quality:scalac_check.bzl", "wartremover_attr")

visibility("private")

def wartremover_version_tests(name):
    """Asserts that only the pinned Scala versions resolve a wartremover plugin."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("2.13.18 resolves its wartremover plugin", wartremover_attr("2.13.18"), "_wartremover_2_13_18"),
            expect_equal("3.3.9 resolves its wartremover plugin", wartremover_attr("3.3.9"), "_wartremover_3_3_9"),
            expect_equal("unpinned 2.13.17 resolves no plugin", wartremover_attr("2.13.17"), None),
            expect_equal("unpinned 3.4.0 resolves no plugin", wartremover_attr("3.4.0"), None),
        ],
    )
