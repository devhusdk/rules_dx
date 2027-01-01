"""Tests which Error Prone checks fail the build of a java_bench."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//java:defs.bzl", "java_bench")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]

def bench_warnings_tests(name):
    """Checks that a warning passes, unless the javacopts of the user make it an error, and that an ignored result fails."""
    java_bench(name = name + "_warning", srcs = ["EmptyCatch.java"], tags = _TAGS)
    java_bench(name = name + "_own", srcs = ["EmptyCatch.java"], javacopts = ["-Xep:EmptyCatch:ERROR"], tags = _TAGS)
    java_bench(name = name + "_error", srcs = ["IgnoredResult.java"], tags = _TAGS)
    build_test(
        name = name + "_build_test",
        size = "small",
        targets = [":%s_warning_bin" % name],
    )
    compile_failures_test(
        name = name + "_fail_test",
        cases = {
            ":%s_error_bin" % name: ("Javac", "[ReturnValueIgnored]"),
            ":%s_own_bin" % name: ("Javac", "[EmptyCatch]"),
        },
    )
