"""Tests that the public JVM macros declare check targets that run the tools of their sources."""

load("//core/testing:check_targets.bzl", "check_results_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing/conformance:defs.bzl", "dx_typecheck_error_test", "dx_typecheck_test")

visibility(["//java/tests/fixtures/checks", "//kotlin/tests/fixtures/checks", "//scala/tests/fixtures/checks"])

def jvm_checks_tests(name, owners, typecheck_error, relaxed = {}, size = "small"):
    """Tests the results of each owner, given as a suffix of name, that the typecheck of each relaxed target, a dict from suffix to source, reports nothing, and the tags of the `_library`, `_no_lint`, `_fuzz` and `_bench` targets."""
    tests = []
    for suffix, shards in owners.items():
        tests += check_results_tests(name = name + suffix, families = shards)
    tests.append(name + "_typecheck_error")
    dx_typecheck_error_test(
        name = tests[-1],
        size = size,
        target = ":" + name + "_typecheck_dirty.typecheck",
        **typecheck_error,
    )
    for suffix, source in relaxed.items():
        tests.append(name + suffix + "_test")
        dx_typecheck_test(
            name = tests[-1],
            size = size,
            lang = typecheck_error["lang"],
            source = source,
            target = ":" + name + suffix + ".typecheck",
        )
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        size = size,
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
            expect_equal("a check target copies the tags of its owner", "requires-network" in native.existing_rule(name + "_library.lint")["tags"], True),
            expect_equal(
                "the fuzz and bench checks are found by the public name",
                [
                    "dx-public-" + name + public in native.existing_rule(name + public + "_bin.lint")["tags"]
                    for public in ["_fuzz", "_bench"]
                ],
                [True, True],
            ),
        ],
    )
    native.test_suite(name = name, tests = tests)
