"""Tests that every public TypeScript macro declares check targets that run the tools of its sources."""

load("//core/testing:check_targets.bzl", "check_results_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing/conformance:defs.bzl", "dx_typecheck_error_test")
load("//typescript:defs.bzl", "typescript_bench", "typescript_binary", "typescript_fuzz_test", "typescript_library", "typescript_test")

visibility(["//typescript/tests/fixtures/checks"])

_SHARDS = {"format": ["biome"], "lint": ["biome", "eslint", "text"], "typecheck": ["js"]}

_CONFIG_SHARDS = {"format": ["biome"], "lint": ["biome", "text"], "typecheck": ["core"]}

def typescript_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    config = {"tsconfig": ":tsconfig"}
    typescript_library(name = library, srcs = ["greet.ts"], **config)
    typescript_library(name = name + "_old_os", srcs = ["old_os.ts"], min_os = {"macos": "15.0"}, **config)
    typescript_library(name = name + "_no_lint", srcs = ["no_lint.ts"], tags = ["negative-fixture", "no-lint"], **config)
    typescript_library(name = name + "_typecheck_dirty", srcs = ["typecheck_dirty.ts"], tags = ["manual"], **config)
    typescript_binary(name = name + "_binary", srcs = ["main.ts"], **config)
    typescript_test(name = name + "_unit", srcs = ["unit.ts"], main = "unit.js", runner = "node", **config)
    typescript_fuzz_test(name = name + "_fuzz", srcs = ["fuzz.ts"], **config)
    typescript_bench(name = name + "_bench", srcs = ["bench.ts"], package_json = "//:package_json", **config)

    tests = []
    for owner, target, shards in [
        (library, library, _SHARDS),
        (name + "_old_os", name + "_old_os_min_os", _SHARDS),
        (name + "_binary", name + "_binary", _SHARDS),
        (name + "_unit", name + "_unit", _SHARDS),
        (name + "_fuzz_bin", name + "_fuzz_bin", _SHARDS),
        (name + "_bench", name + "_bench", _SHARDS),
        ("tsconfig", "tsconfig", _CONFIG_SHARDS),
    ]:
        tests += check_results_tests(name = owner, families = shards, target = target)
    tests.append(name + "_typecheck_error")
    dx_typecheck_error_test(
        name = tests[-1],
        lang = "typescript",
        line = 1,
        rule = "TS2322",
        source = "typecheck_dirty.ts",
        target = ":" + name + "_typecheck_dirty.typecheck",
    )
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
            expect_equal("a fuzz test leaves its check targets to its binary", declared_check_kinds(name + "_fuzz"), []),
        ],
    )
    native.test_suite(name = name, tests = tests)
