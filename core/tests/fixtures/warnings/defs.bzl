"""Tests that a compiler warning fails a target unless its attribute allows warnings."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]

def warning_tests(name, cases):
    """Checks each of cases, a dict from target name to (rule, source, suffix of the target that compiles it, mnemonic, message): it fails by default and builds once warnings are allowed."""
    failures = {}
    for case, (rule, src, suffix, mnemonic, message) in cases.items():
        rule(name = case, srcs = [src], tags = _TAGS)
        rule(name = case + "_allowed", srcs = [src], tags = _TAGS, warnings_as_errors = False)
        failures[":" + case + suffix] = (mnemonic, message)
    compile_failures_test(
        name = name + "_fail_test",
        cases = failures,
    )
    build_test(
        name = name + "_allowed_test",
        size = "small",
        targets = [":%s_allowed" % case for case in cases],
    )
