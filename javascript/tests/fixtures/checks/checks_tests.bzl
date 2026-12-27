"""Tests that every public JavaScript macro declares check targets that run the tools of its sources."""

load("//core/testing:check_targets.bzl", "check_results_tests", "check_tools_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//javascript:defs.bzl", "javascript_bench", "javascript_binary", "javascript_fuzz_test", "javascript_library", "javascript_test")

visibility(["//javascript/tests/fixtures/checks"])

_SHARDS = {"format": ["biome"], "lint": ["biome", "eslint", "text"], "typecheck": []}

_LIBRARY_SHARDS = _SHARDS | {"typecheck": ["js"]}

_JAVASCRIPT_CLASSES = ["javascript", "jsx"]

_LIBRARY_CLASSES = _JAVASCRIPT_CLASSES + ["css", "graphql", "html", "json", "json5", "jsonc", "less", "scss"]

def javascript_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    javascript_library(name = library, srcs = ["greet.js"], tags = ["requires-network"])
    javascript_library(name = name + "_json", srcs = ["greeting.json"])
    javascript_library(name = name + "_old_os", srcs = ["old_os.js"], min_os = {"macos": "15.0"})
    javascript_library(name = name + "_no_lint", srcs = ["no_lint.js"], tags = ["negative-fixture", "no-lint"])
    javascript_binary(name = name + "_binary", main = "run.cjs")
    javascript_test(name = name + "_unit", main = "run.cjs", runner = "node")
    javascript_fuzz_test(name = name + "_fuzz", srcs = ["fuzz.cjs"])
    javascript_bench(name = name + "_bench", srcs = ["bench.mjs"])

    tests = []
    for owner, target, shards in [
        (library, library, _LIBRARY_SHARDS),
        (name + "_json", name + "_json", {"format": ["biome"], "lint": ["biome", "text"], "typecheck": ["core"]}),
        (name + "_old_os", name + "_old_os_min_os", _LIBRARY_SHARDS),
        (name + "_binary", name + "_binary", _SHARDS),
        (name + "_unit", name + "_unit", _SHARDS),
        (name + "_fuzz_bin", name + "_fuzz_bin", _LIBRARY_SHARDS),
        (name + "_bench", name + "_bench", _SHARDS),
    ]:
        tests += check_results_tests(name = owner, families = shards, target = target)
    for owner in [library, name + "_binary", name + "_unit"]:
        tests += check_tools_tests(name = owner, owner = owner, only_classes = _JAVASCRIPT_CLASSES)
    tests += check_tools_tests(name = name + "_json", owner = name + "_json", only_classes = _LIBRARY_CLASSES)
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
            expect_equal("a fuzz test leaves its check targets to its binary", declared_check_kinds(name + "_fuzz"), []),
            expect_equal("a check target copies the tags of its owner", "requires-network" in native.existing_rule(library + ".lint")["tags"], True),
        ],
    )
    native.test_suite(name = name, tests = tests)
