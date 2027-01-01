"""The targets of each public Scala macro whose check targets are tested."""

load("//java/tests:jvm_checks_tests.bzl", "jvm_checks_tests")
load("//scala:defs.bzl", "scala_bench", "scala_binary", "scala_fuzz_test", "scala_library", "scala_test")

visibility(["//scala/tests/fixtures/checks"])

_SHARDS = {"format": ["scala"], "lint": ["scala", "text"], "typecheck": ["scala"]}
_WITH_JAVA_SHARDS = {"format": ["jvm", "scala"], "lint": ["bytecode", "jvm", "scala", "text"], "typecheck": ["scala"]}
_SCALATEST = [
    "@maven//:org_scalactic_scalactic_2_13",
    "@maven//:org_scalatest_scalatest_compatible",
    "@maven//:org_scalatest_scalatest_core_2_13",
    "@maven//:org_scalatest_scalatest_flatspec_2_13",
]

def scala_checks_tests(name):
    """Declares one target of each macro and the tests of their check targets."""
    deps = [":" + name + "_library"]
    scala_library(name = name + "_library", srcs = ["Greet.scala"], tags = ["requires-network"])
    scala_library(name = name + "_mixed", srcs = ["Loud.java", "LoudGreet.scala"])
    scala_library(name = name + "_no_lint", srcs = ["Greet.scala"], tags = ["negative-fixture", "no-lint"])
    scala_library(name = name + "_typecheck_dirty", srcs = ["TypecheckDirty.scala"], scalacopts = ["-Werror:false"], tags = ["manual"])
    scala_library(name = name + "_typecheck_relaxed", srcs = ["TypecheckRelaxed.scala"], scalacopts = ["-Wconf:cat=unused:s"], tags = ["manual"])
    scala_binary(name = name + "_binary", srcs = ["Main.scala"], main_class = "checks.Main", deps = deps)
    scala_test(name = name + "_unit", srcs = ["GreetTest.scala"], deps = deps + _SCALATEST)
    scala_fuzz_test(name = name + "_fuzz", srcs = ["GreetFuzz.scala"], target_class = "checks.GreetFuzz", deps = deps)
    scala_bench(name = name + "_bench", srcs = ["GreetBench.scala"], deps = deps)
    jvm_checks_tests(
        name = name,
        owners = {suffix: _SHARDS for suffix in ["_library", "_binary", "_unit", "_fuzz_bin", "_bench_bin"]} | {"_mixed": _WITH_JAVA_SHARDS},
        relaxed = {"_typecheck_relaxed": "TypecheckRelaxed.scala"},
        typecheck_error = {"lang": "scala", "line": 4, "rule": "wartremover:Null", "source": "TypecheckDirty.scala"},
    )
