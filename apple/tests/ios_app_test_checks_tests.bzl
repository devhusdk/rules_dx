"""Tests of the check targets that apple_ios_app_test declares for its native sources."""

load("//apple:defs.bzl", "apple_ios_app_test")
load("//core/testing:check_targets.bzl", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility("private")

_KINDS = ["format", "lint", "typecheck"]

def _tagged(targets, tag):
    return [tag in native.existing_rule(target)["tags"] for target in targets]

def ios_app_test_checks_tests(name, srcs, app):
    """Declares one app test that wildcards check and one its user made manual, and tests the check targets of both."""
    by_default = name + "_default"
    by_hand = name + "_manual"
    for test, tags in {by_default: [], by_hand: ["manual"]}.items():
        apple_ios_app_test(
            name = test,
            size = "large",
            srcs = srcs,
            app = app,
            device_type = "iPhone 16",
            os_version = "18.5",
            tags = tags,
            # Why: a subject the check targets analyze; it is never run.
            target_compatible_with = ["@platforms//:incompatible"],
        )
    checks = {test: [test + "_sources." + kind for kind in _KINDS] for test in [by_default, by_hand]}
    starlark_test(
        name = name,
        size = "small",
        mode = "load",
        checks = [
            expect_equal("both tests have every check target", [declared_check_kinds(test + "_sources") for test in checks], [_KINDS, _KINDS]),
            expect_equal("dx finds the checks by the name of the test", [_tagged(targets, "dx-public-" + test) for test, targets in checks.items()], [[True] * 3] * 2),
            expect_equal("dx runs the checks in //... unless the user made the test manual", [_tagged(targets, "dx-manual-owner") for targets in checks.values()], [[False] * 3, [True] * 3]),
            expect_equal("only a manual test has manual sources", _tagged([test + "_sources" for test in checks], "manual"), [False, True]),
            expect_equal("//... never builds the library for the host", _tagged([test + "_lib" for test in checks], "manual"), [True, True]),
        ],
    )
    check_tools_tests(name = by_default, owner = by_default + "_sources")
