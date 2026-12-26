"""Checks that a warning in Java code fails every kotlin_* and scala_* macro, and that clean Java code builds."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//kotlin:defs.bzl", "kotlin_bench", "kotlin_binary", "kotlin_fuzz_test", "kotlin_library", "kotlin_test")
load("//scala:defs.bzl", "scala_bench", "scala_binary", "scala_fuzz_test", "scala_library", "scala_test")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_CLEAN_TAGS = ["manual"]

_WARNING_TAGS = _CLEAN_TAGS + ["negative-fixture", "no-lint", "no-typecheck"]

_FAILURE = ("Javac", "error: [rawtypes] found raw type: List")

_MACROS = {
    "kotlin": (kotlin_library, kotlin_binary, kotlin_test, kotlin_fuzz_test, kotlin_bench),
    "scala": (scala_library, scala_binary, scala_test, scala_fuzz_test, scala_bench),
}

def _targets(language, java_class, tags):
    """Declares one target of each macro and returns the labels that compile the source."""
    library, binary, test, fuzz_test, bench = _MACROS[language]
    prefix = "%s_%s_" % (language, java_class)
    srcs = [java_class + ".java"]
    main_class = "warnings." + java_class
    library(name = prefix + "library", testonly = True, srcs = srcs, tags = tags)
    binary(name = prefix + "binary", testonly = True, srcs = srcs, main_class = main_class, tags = tags)
    test(name = prefix + "test", size = "small", srcs = srcs, main_class = main_class, tags = tags)
    fuzz_test(name = prefix + "fuzz", srcs = srcs, tags = tags, target_class = main_class)
    bench(name = prefix + "bench", srcs = srcs, tags = tags)
    return [":" + prefix + target for target in ["library", "binary", "test", "fuzz_bin", "bench_bin"]]

def java_warning_tests(name):
    """Compiles a Java source with a raw type and a clean one in each macro."""
    for language in _MACROS:
        compile_failures_test(
            name = "%s_%s_test" % (name, language),
            cases = {target: _FAILURE for target in _targets(language, "RawType", _WARNING_TAGS)},
        )
        build_test(
            name = "%s_%s_clean_test" % (name, language),
            size = "small",
            targets = _targets(language, "Clean", _CLEAN_TAGS),
        )
