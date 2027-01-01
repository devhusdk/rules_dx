"""Tests that a check Error Prone itself makes an error fails the build until the target turns it off."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//java:defs.bzl", "java_library")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_FAILING = {
    "default": {},
    "compiler_warnings": {"javacopts": ["-Werror:none"]},
}

_BUILDING = {
    "all": {"javacopts": ["-XepAllErrorsAsWarnings"]},
    "off": {"javacopts": ["-Xep:ReturnValueIgnored:OFF"]},
    "off_second_name": {"javacopts": ["-Xep:CheckReturnValue:OFF"]},
}

def ignored_result_tests(name):
    """Checks the message of each library of _FAILING and builds each of _BUILDING."""
    for case, kwargs in (_FAILING | _BUILDING).items():
        java_library(
            name = "%s_%s" % (name, case),
            srcs = ["IgnoredResult.java"],
            tags = ["manual", "negative-fixture", "no-lint", "no-typecheck"],
            **kwargs,
        )
    compile_failures_test(
        name = name + "_fail_test",
        cases = {":%s_%s" % (name, case): ("Javac", "Return value of 'toUpperCase' must be used") for case in _FAILING},
    )
    build_test(
        name = name + "_build_test",
        size = "small",
        targets = [":%s_%s" % (name, case) for case in _BUILDING],
    )
