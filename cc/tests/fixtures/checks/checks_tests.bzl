"""Tests that every public C and C++ macro declares check targets that run the tools of its sources."""

load("//cc:defs.bzl", "cc_bench", "cc_binary", "cc_fuzz_test", "cc_library", "cc_objc_library", "cc_test")
load("//core/testing:check_targets.bzl", "check_results_tests", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")

visibility(["//cc/tests/fixtures/checks"])

_SHARDS = {"format": ["cc"], "lint": ["cc", "text"], "typecheck": ["cc"]}

def cc_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    deps = [":" + library]
    cc_library(name = library, srcs = ["twice.cc"], hdrs = ["twice.h"], tags = ["requires-network"])
    cc_library(name = name + "_old_os", srcs = ["twice.cc"], hdrs = ["twice.h"], min_os = {"macos": "15.0"})
    cc_library(name = name + "_mixed", srcs = ["half.c", "twice.cc"], hdrs = ["half.h", "twice.h"])
    cc_library(name = name + "_no_lint", srcs = ["twice.cc"], hdrs = ["twice.h"], tags = ["negative-fixture", "no-lint"])

    # Why: needs the Apple toolchain, which only macOS has.
    cc_objc_library(name = name + "_objc", srcs = ["greet.m"], tags = ["negative-fixture", "no-format"], target_compatible_with = ["@platforms//os:macos"])
    cc_binary(name = name + "_binary", srcs = ["main.cc"], deps = deps)
    cc_test(name = name + "_unit", srcs = ["main.cc"], deps = deps)
    cc_test(name = name + "_wasi", srcs = ["main.cc"], platforms = ["wasip1_wasm32"], deps = deps)
    cc_fuzz_test(name = name + "_fuzz", srcs = ["fuzz.cc"], deps = deps)
    cc_bench(name = name + "_bench", srcs = ["bench.cc"], deps = deps)

    tests = []
    for owner, target in [
        (library, library),
        (name + "_old_os", name + "_old_os_min_os"),
        (name + "_mixed", name + "_mixed"),
        (name + "_binary", name + "_binary"),
        (name + "_unit", name + "_unit"),
        (name + "_wasi", name + "_wasi"),
        (name + "_fuzz_bin", name + "_fuzz_bin"),
        (name + "_bench_bin", name + "_bench_bin"),
    ]:
        tests += check_results_tests(name = owner, families = _SHARDS, target = target)
    tests += check_tools_tests(name = name + "_mixed", owner = name + "_mixed", only_classes = ["c", "cpp"])
    tests += check_tools_tests(name = name + "_objc", owner = name + "_objc")
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
            expect_equal("a no-format Objective-C library has the other check targets", declared_check_kinds(name + "_objc"), ["lint", "typecheck"]),
            expect_equal("a check target copies the tags of its owner", "requires-network" in native.existing_rule(library + ".lint")["tags"], True),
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
