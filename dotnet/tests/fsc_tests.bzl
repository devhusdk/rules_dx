"""Unit tests for the warnings the fsc typecheck turns on."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//dotnet/private/quality:fsc.bzl", "fsc_warnon_args")

visibility("private")

def fsc_unit_tests(name, size):
    """Declares the fsc unit tests."""
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal(
                "nowarn and compiler options each silence their own code",
                fsc_warnon_args(["1182", "FS3390"], ["--nowarn:3559,3560"]),
                ["--warnon:3582"],
            ),
        ],
    )
