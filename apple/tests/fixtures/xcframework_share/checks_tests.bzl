"""Tests of the check targets that apple_ios_xcframework declares for its headers."""

load("//core/testing:check_targets.bzl", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

_KINDS = ["format", "lint", "typecheck"]

def xcframework_checks_tests(name, framework):
    """Tests the check targets of the headers of framework, an apple_ios_xcframework of this package."""
    headers = framework + "_headers"
    starlark_test(
        name = name,
        size = "small",
        mode = "load",
        checks = [
            expect_equal("the headers have every check target", declared_check_kinds(headers), _KINDS),
            expect_equal(
                "dx finds the checks by the name of the framework",
                ["dx-public-" + framework in native.existing_rule(headers + "." + kind)["tags"] for kind in _KINDS],
                [True] * len(_KINDS),
            ),
        ],
    )
    check_tools_tests(name = framework, owner = headers)
