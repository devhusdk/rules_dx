"""The targets of each public Kotlin macro whose check targets are tested."""

load("//java/tests:jvm_checks_tests.bzl", "jvm_checks_tests")
load("//kotlin:defs.bzl", "kotlin_bench", "kotlin_binary", "kotlin_fuzz_test", "kotlin_library", "kotlin_test", "kotlinc_options")

visibility(["//kotlin/tests/fixtures/checks"])

_SHARDS = {"format": ["kotlin"], "lint": ["kotlin", "text"], "typecheck": ["kotlin"]}
_WITH_JAVA_SHARDS = {"format": ["jvm", "kotlin"], "lint": ["bytecode", "jvm", "kotlin", "text"], "typecheck": ["kotlin"]}

def kotlin_checks_tests(name):
    """Declares one target of each macro and the tests of their check targets."""
    deps = [":" + name + "_library"]
    kotlin_library(name = name + "_library", srcs = ["Greet.kt"], tags = ["requires-network"])
    kotlin_library(name = name + "_mixed", srcs = ["Loud.java", "LoudGreet.kt"])
    kotlin_library(name = name + "_no_lint", srcs = ["Greet.kt"], tags = ["negative-fixture", "no-lint"])
    kotlinc_options(name = name + "_report", base = "//kotlin:kotlinc_opts", warn = "report")
    kotlin_library(name = name + "_typecheck_dirty", srcs = ["TypecheckDirty.kt"], kotlinc_opts = name + "_report", tags = ["manual"])
    kotlin_binary(name = name + "_binary", srcs = ["Main.kt"], main_class = "checks.MainKt", deps = deps)
    kotlin_test(name = name + "_unit", srcs = ["GreetTest.kt"], test_class = "checks.GreetTest", deps = deps + ["@maven//:junit_junit"])
    kotlin_fuzz_test(name = name + "_fuzz", srcs = ["GreetFuzz.kt"], target_class = "checks.GreetFuzz", deps = deps)
    kotlin_bench(name = name + "_bench", srcs = ["GreetBench.kt"], deps = deps)
    jvm_checks_tests(
        name = name,
        owners = {suffix: _SHARDS for suffix in ["_library", "_binary", "_unit", "_fuzz_bin", "_bench_bin"]} | {"_mixed": _WITH_JAVA_SHARDS},
        typecheck_error = {"lang": "kotlin", "line": 7, "rule": "UNUSED_VARIABLE", "source": "TypecheckDirty.kt"},
    )
