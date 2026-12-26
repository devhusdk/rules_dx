"""Tests that every public Go macro declares check targets that run the tools of its sources."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality:sources.bzl", "CAPABILITIES")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//go:defs.bzl", "go_bench", "go_binary", "go_fuzz_test", "go_library", "go_test")
load("//tools/testing/conformance:defs.bzl", "dx_typecheck_error_test")

visibility(["//go/tests/fixtures/checks"])

_GO_SHARDS = {"format": ["go"], "lint": ["go", "text"], "typecheck": ["go"]}
_GO_AND_C_SHARDS = _GO_SHARDS | {"format": ["cc", "go"]}

def _results_impl(env, target):
    asserts.equals(env, env.ctx.attr.results, sorted([f.basename for f in target[OutputGroupInfo].dx_results.to_list()]))

_results_test = target_test(_results_impl, attrs = {"results": attr.string_list(doc = "The result files of the check target.")})

def _declared_kinds(owner):
    return [kind for kind in sorted(CAPABILITIES) if native.existing_rule(owner + "." + kind) != None]

def go_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    embed = [":" + library]
    go_library(name = library, srcs = ["greet.go"], importpath = "rules_dx/go/tests/fixtures/checks", tags = ["requires-network"])
    go_library(name = name + "_old_os", srcs = ["greet.go"], importpath = "rules_dx/go/tests/fixtures/checks/minos", min_os = {"macos": "15.0"})
    go_library(name = name + "_mixed", srcs = ["greet.go", "twice.h"], importpath = "rules_dx/go/tests/fixtures/checks/mixed", tags = ["manual"])
    go_library(
        name = name + "_select",
        srcs = select({"@platforms//os:windows": ["greet.go"], "//conditions:default": ["greet.go"]}),
        importpath = "rules_dx/go/tests/fixtures/checks/selected",
        tags = ["manual"],
    )
    go_library(
        name = name + "_select_mixed",
        srcs = ["greet.go"] + select({"//conditions:default": ["twice.h"]}),
        importpath = "rules_dx/go/tests/fixtures/checks/selectedmixed",
        tags = ["manual"],
    )
    go_library(name = name + "_typecheck_dirty", srcs = ["typecheck_dirty.go"], importpath = "rules_dx/go/tests/fixtures/checks/typecheckdirty", tags = ["manual"])
    go_library(name = name + "_no_lint", srcs = ["greet.go"], importpath = "rules_dx/go/tests/fixtures/checks/nolint", tags = ["no-lint"])
    go_library(name = name + "_hinted", srcs = ["greet.go"], aspect_hints = ["//go/tests/fixtures/govet:excludes"], importpath = "rules_dx/go/tests/fixtures/checks/hinted")
    go_binary(name = name + "_binary", srcs = ["main.go"], importpath = "rules_dx/go/tests/fixtures/checks/main", deps = embed)
    go_test(name = name + "_unit", srcs = ["greet_test.go"], embed = embed)
    go_test(name = name + "_wasi", srcs = ["greet_test.go"], embed = embed, platforms = ["wasip1_wasm32"])
    go_fuzz_test(name = name + "_fuzz", srcs = ["speed_test.go"], embed = embed)
    go_bench(name = name + "_bench", srcs = ["speed_test.go"], embed = embed)

    tests = []
    for owner, target, shards in [
        (library, library, _GO_SHARDS),
        (name + "_old_os", name + "_old_os_min_os", _GO_SHARDS),
        (name + "_mixed", name + "_mixed", _GO_AND_C_SHARDS),
        (name + "_select", name + "_select", _GO_SHARDS),
        (name + "_select_mixed", name + "_select_mixed", _GO_AND_C_SHARDS),
        (name + "_hinted", name + "_hinted", _GO_SHARDS),
        (name + "_binary", name + "_binary", _GO_SHARDS),
        (name + "_unit", name + "_unit", _GO_SHARDS),
        (name + "_wasi", name + "_wasi", _GO_SHARDS),
        (name + "_fuzz_bin", name + "_fuzz_bin", _GO_SHARDS),
        (name + "_bench_bin", name + "_bench_bin", _GO_SHARDS),
    ]:
        for kind, families in shards.items():
            tests.append(owner + "_" + kind + "_results")
            _results_test(
                name = tests[-1],
                size = "small",
                results = [target + "-real-" + kind + "-" + family + ".pb" for family in families],
                target_under_test = ":" + owner + "." + kind,
            )
    tests.append(name + "_typecheck_error")
    dx_typecheck_error_test(
        name = tests[-1],
        lang = "go",
        line = 4,
        rule = "typecheck",
        source = "typecheck_dirty.go",
        target = ":" + name + "_typecheck_dirty.typecheck",
    )
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", _declared_kinds(name + "_no_lint"), ["format", "typecheck"]),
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
