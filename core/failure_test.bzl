"""Hermetic expected-failure proofs."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load(":platform_analysistest.bzl", "platform_analysistest")

visibility("public")

def _starlark_failure_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, ctx.attr.expected_failure_substring)
    return analysistest.end(env)

def failure_test_rule(config_settings = {}, extra_target_under_test_aspects = [], cross_tests = False):
    """Returns an expected-failure analysis test rule."""
    return platform_analysistest(
        _starlark_failure_impl,
        expect_failure = True,
        config_settings = dicts.add({"//command_line_option:collect_code_coverage": False}, config_settings),
        extra_target_under_test_aspects = extra_target_under_test_aspects,
        cross_tests = cross_tests,
        attrs = {
            "expected_failure_substring": attr.string(
                doc = "Substring the expected analysis failure message must contain.",
                mandatory = True,
            ),
        },
    )

_starlark_failure_test = failure_test_rule()

def failure_test(name, target, expected_failure_substring, **kwargs):
    """Asserts one analysis-time fail() fires with the expected diagnostic."""
    kwargs.setdefault("size", "small")
    _starlark_failure_test(
        name = name,
        target_under_test = target,
        expected_failure_substring = expected_failure_substring,
        **kwargs,
    )

def failure_tests(name, cases, **shared):
    """Declares a failure_test per case and a suite; cases maps each test name to (target, expected substring)."""
    if not cases:
        fail("failure_tests " + name + ": cases must name at least one test")
    for test, (target, substring) in cases.items():
        failure_test(
            name = test,
            target = target,
            expected_failure_substring = substring,
            **shared,
        )
    native.test_suite(name = name, tests = [":" + test for test in cases])
