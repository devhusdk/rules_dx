"""Tests that every public Swift macro declares check targets that run the tools of its sources."""

load("//core:platform_key.bzl", "only_on")
load("//core/testing:check_targets.bzl", "check_results_tests", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//swift:defs.bzl", "swift_bench", "swift_binary", "swift_fuzz_test", "swift_library", "swift_test")

visibility(["//swift/tests/fixtures/checks"])

_SHARDS = {"format": ["swift"], "lint": ["swift", "text"], "typecheck": ["swift"]}

def swift_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    deps = [":" + library]
    swift_library(name = library, srcs = ["twice.swift"], module_name = "Twice", tags = ["requires-network"])
    swift_library(name = name + "_old_os", srcs = ["twice.swift"], min_os = {"macos": "15.0"})
    swift_library(name = name + "_no_lint", srcs = ["twice.swift"], tags = ["negative-fixture", "no-lint"])
    swift_binary(name = name + "_binary", srcs = ["main.swift"], deps = deps)
    swift_test(name = name + "_unit", srcs = ["twice_test.swift"], deps = deps)
    swift_fuzz_test(name = name + "_fuzz", srcs = ["fuzz.swift"], deps = deps)
    swift_bench(
        name = name + "_bench",
        srcs = ["bench.swift"],
        target_compatible_with = only_on(["@platforms//os:linux", "@platforms//os:macos"]),
        deps = deps,
    )

    tests = []
    for owner, target in [
        (library, library),
        (name + "_old_os", name + "_old_os_min_os"),
        (name + "_binary", name + "_binary"),
        (name + "_unit", name + "_unit"),
        (name + "_fuzz_bin", name + "_fuzz_bin"),
        (name + "_bench_bin", name + "_bench_bin"),
    ]:
        tests += check_results_tests(name = owner, families = _SHARDS, target = target)
    tests += check_tools_tests(name = library, owner = library, only_classes = ["swift"])
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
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
