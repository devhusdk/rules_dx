"""Unit tests for the compile context of fsharplint."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//dotnet/private/quality:dotnet.bzl", "fsharplint_sources")

visibility("private")

def fsharplint_unit_tests(name, size):
    """Declares the fsharplint unit tests."""
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal(
                "the entry point of a runner in another repository is left out, and the other sources keep their order",
                fsharplint_sources([
                    struct(short_path = "tests/Shared.fs"),
                    struct(short_path = "tests/AppTests.fs"),
                    struct(short_path = "../rules_dx+/fsharp/private/XunitV2Main.fs"),
                ]),
                [
                    "tests/Shared.fs",
                    "tests/AppTests.fs",
                ],
            ),
        ],
    )
