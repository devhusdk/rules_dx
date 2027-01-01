"""The targets of each public Java macro whose check targets are tested."""

load("//java:defs.bzl", "java_bench", "java_binary", "java_fuzz_test", "java_library", "java_test")
load("//java/tests:jvm_checks_tests.bzl", "jvm_checks_tests")

visibility(["//java/tests/fixtures/checks"])

_SHARDS = {"format": ["jvm"], "lint": ["bytecode", "jvm", "text"], "typecheck": ["jvm"]}

def java_checks_tests(name):
    """Declares one target of each macro and the tests of their check targets."""
    deps = [":" + name + "_library"]
    java_library(name = name + "_library", srcs = ["Greet.java"], tags = ["requires-network"])
    java_library(name = name + "_no_lint", srcs = ["Greet.java"], tags = ["negative-fixture", "no-lint"])
    java_library(name = name + "_typecheck_dirty", srcs = ["TypecheckDirty.java"], javacopts = ["-Werror:none", "-XepAllErrorsAsWarnings"], tags = ["manual"])
    java_library(name = name + "_typecheck_relaxed", srcs = ["TypecheckDirty.java"], javacopts = ["-Xep:StringCaseLocaleUsage:OFF"], tags = ["manual"])
    java_binary(name = name + "_binary", srcs = ["Main.java"], main_class = "checks.Main", deps = deps)
    java_test(name = name + "_unit", srcs = ["GreetTest.java"], test_class = "checks.GreetTest", deps = deps + ["@maven//:junit_junit"])
    java_fuzz_test(name = name + "_fuzz", srcs = ["GreetFuzz.java"], target_class = "checks.GreetFuzz", deps = deps)
    java_bench(name = name + "_bench", srcs = ["GreetBench.java"], deps = deps)
    jvm_checks_tests(
        name = name,
        owners = {suffix: _SHARDS for suffix in ["_library", "_binary", "_unit", "_fuzz_bin", "_bench_bin"]},
        relaxed = {"_typecheck_relaxed": "TypecheckDirty.java"},
        typecheck_error = {"lang": "java", "line": 9, "rule": "StringCaseLocaleUsage", "source": "TypecheckDirty.java"},
    )
