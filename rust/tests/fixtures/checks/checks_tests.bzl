"""Tests that every public Rust macro declares check targets that run the tools of its sources."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//core/testing:check_targets.bzl", "check_results_tests", "declared_check_kinds")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//rust:defs.bzl", "rust_bench", "rust_binary", "rust_build_script", "rust_fuzz_test", "rust_library", "rust_proc_macro", "rust_shared_library", "rust_static_library", "rust_test")
load("//rust:wasm_bindgen.bzl", "rust_wasm_bindgen_binary", "rust_wasm_bindgen_test")
load("//rust/tests:rust_clippy_tests.bzl", "clippy_graph_test", "clippy_notes_test", "clippy_unsafe_code_test")

visibility(["//rust/tests/fixtures/checks"])

_SHARDS = {"format": ["rust"], "lint": ["rust", "text"], "typecheck": ["rust"]}

_KINDS = ["format", "lint", "typecheck"]

# Why: a constraint nothing satisfies, to check that the generated targets copy it.
_NOWHERE = [str(Label("@platforms//:incompatible"))]

_NO_CLIPPY_TAGS = ["negative-fixture", "no-lint-clippy"]

def _tagged(owner, tag):
    return [tag in native.existing_rule(owner + "." + kind)["tags"] for kind in _KINDS]

def _lint_tests(target):
    return [test for test in ["_lint_test", "_cross_lint_test"] if native.existing_rule(target + test) != None]

def _limits(target):
    return [str(Label(limit)) for limit in native.existing_rule(target)["target_compatible_with"]]

def _browser_test_crate_impl(env, target):
    crate = target[rust_common.crate_info]
    asserts.true(env, crate.is_test, "the checks of a browser test leave out its code under cfg(test)")
    asserts.equals(env, ["web_browser.rs"], [f.basename for f in crate.srcs.to_list()])

_browser_test_crate_test = target_test(_browser_test_crate_impl)

def _browser_bundle_sources_impl(env, target):
    asserts.equals(env, {}, target[QualitySourcesInfo].direct_sources, "Clippy without cfg(test) reports the deps of the test as unused")

_browser_bundle_sources_test = target_test(_browser_bundle_sources_impl)

def rust_checks_tests(name):
    """Declares one target of each macro and a test of the result files of each of its check targets."""
    library = name + "_library"
    web = name + "_web"
    deps = [":" + library]
    rust_library(name = library, srcs = ["greet.rs"], tags = ["requires-network"])
    rust_library(name = name + "_old_os", srcs = ["greet.rs"], min_os = {"macos": "15.0"})
    rust_library(name = name + "_select", srcs = select({"@platforms//os:windows": ["greet.rs"], "//conditions:default": ["greet.rs"]}), crate_root = "greet.rs", tags = ["manual"])
    rust_library(name = name + "_no_lint", srcs = ["greet.rs"], tags = ["negative-fixture", "no-lint"])
    rust_library(name = name + "_no_clippy", srcs = ["greet.rs"], tags = _NO_CLIPPY_TAGS)
    rust_static_library(name = name + "_static", srcs = ["greet.rs"])
    rust_shared_library(name = name + "_shared", srcs = ["greet.rs"])
    rust_proc_macro(name = name + "_macro", srcs = ["noop_derive.rs"])
    rust_binary(name = name + "_binary", srcs = ["main.rs"], deps = deps)
    rust_test(name = name + "_unit", srcs = ["greet_test.rs"], deps = deps)
    rust_test(name = name + "_wasi", srcs = ["greet_test.rs"], platforms = ["wasip1_wasm32"], deps = deps)
    rust_fuzz_test(name = name + "_fuzz", srcs = ["greet_fuzz.rs"], tags = ["manual"], deps = deps + ["@dx_rust_fixture_crates//libfuzzer-sys"])
    rust_bench(name = name + "_bench", srcs = ["speed_bench.rs"], tags = ["manual"], deps = deps)
    rust_build_script(name = name + "_script", srcs = ["build.rs"], pkg_name = "checks", version = "0.1.0")
    rust_build_script(name = name + "_manual_script", srcs = ["build.rs"], pkg_name = "checks", tags = ["manual", "negative-fixture", "no-lint"], version = "0.1.0")
    rust_build_script(name = name + "_other_os_script", srcs = ["build.rs"], pkg_name = "checks", target_compatible_with = _NOWHERE, version = "0.1.0")
    rust_wasm_bindgen_binary(name = web, srcs = ["web_main.rs"])
    rust_wasm_bindgen_test(
        name = name + "_web_unit",
        srcs = ["web_browser.rs"],
        tags = ["manual"],
        deps = deps + ["//rust:wasm_bindgen_test"],
    )
    rust_wasm_bindgen_test(
        name = name + "_web_unsafe",
        size = "small",
        srcs = ["web_browser_unsafe.rs"],
        allow_unsafe_code = True,
        deps = ["//rust:wasm_bindgen_test"],
    )
    rust_wasm_bindgen_test(
        name = name + "_web_no_clippy",
        size = "small",
        srcs = ["web_browser.rs"],
        tags = _NO_CLIPPY_TAGS,
        deps = deps + ["//rust:wasm_bindgen_test"],
    )
    rust_wasm_bindgen_test(name = name + "_web_crate", crate = ":" + web, tags = ["manual"])

    tests = []
    for owner, target in [
        (library, library),
        (name + "_old_os", name + "_old_os_min_os"),
        (name + "_select", name + "_select"),
        (name + "_static", name + "_static"),
        (name + "_shared", name + "_shared"),
        (name + "_macro", name + "_macro"),
        (name + "_binary", name + "_binary"),
        (name + "_unit", name + "_unit"),
        (name + "_wasi", name + "_wasi"),
        (name + "_fuzz_bin", name + "_fuzz_bin_crate"),
        (name + "_bench_bin", name + "_bench_bin"),
        (name + "_script", name + "_script_"),
        (web, web),
        (name + "_web_unit", name + "_web_unit_test_crate"),
    ]:
        tests += check_results_tests(name = owner, families = _SHARDS, target = target)
    for owner, target, source in [
        (name + "_no_clippy", name + "_no_clippy", "greet.rs"),
        (name + "_web_no_clippy", name + "_web_no_clippy_test_crate", "web_browser.rs"),
    ]:
        tests += check_results_tests(name = owner, families = _SHARDS | {"lint": ["text"]}, target = target)
        tests.append(owner + "_notes")
        clippy_notes_test(
            name = tests[-1],
            size = "small",
            notes = ["clippy on %s/%s: skipped, the target is tagged no-lint-clippy\n" % (native.package_name(), source)],
            target_under_test = ":" + target,
        )
    tests.append(name + "_web_unit_cfg_test")
    _browser_test_crate_test(
        name = tests[-1],
        size = "small",
        target_under_test = ":" + name + "_web_unit_test_crate",
    )
    tests.append(name + "_web_unit_bundle_sources")
    _browser_bundle_sources_test(
        name = tests[-1],
        size = "small",
        target_under_test = ":" + name + "_web_unit_crate",
    )
    tests.append(name + "_web_unit_clippy_graph")
    clippy_graph_test(
        name = tests[-1],
        size = "small",
        clippy_metadata = [":" + library + "_upstream"],
        target_under_test = ":" + name + "_web_unit_test_crate_upstream",
    )
    for owner, allowed in [("_web_unit", False), ("_web_unsafe", True)]:
        tests.append(name + owner + "_unsafe_code")
        clippy_unsafe_code_test(
            name = tests[-1],
            size = "small",
            allowed = allowed,
            target_under_test = ":" + name + owner + "_test_crate_upstream",
        )
    tests.append(name + "_tags")
    starlark_test(
        name = tests[-1],
        mode = "load",
        checks = [
            expect_equal("a no-lint library has the other check targets", declared_check_kinds(name + "_no_lint"), ["format", "typecheck"]),
            expect_equal("a no-lint build script has the other check targets", declared_check_kinds(name + "_manual_script"), ["format", "typecheck"]),
            expect_equal("a no-lint target has no lint tests", [_lint_tests(name + owner) for owner in ["_no_lint", "_manual_script_"]], [[]] * 2),
            expect_equal("a no-lint-clippy target has no lint tests, which run Clippy only", [_lint_tests(name + owner) for owner in ["_no_clippy", "_web_no_clippy_test_crate"]], [[]] * 2),
            expect_equal("the lint tests of a library read it built for its min_os", [_lint_tests(name + owner) for owner in ["_old_os", "_old_os_min_os"]], [[], ["_lint_test", "_cross_lint_test"]]),
            expect_equal("the checks and the lint test of a build script are limited as it is", [_limits(name + "_other_os_script" + check) for check in ["." + kind for kind in _KINDS] + ["__lint_test"]], [_NOWHERE] * 4),
            expect_equal("a browser test of a crate has every check target", declared_check_kinds(name + "_web_crate"), _KINDS),
            expect_equal("a check target copies the tags of its owner", _tagged(library, "requires-network"), [True] * 3),
            expect_equal("//... checks a build script unless its user made it manual", [_tagged(name + "_script", "dx-manual-owner"), "dx-manual-owner" in native.existing_rule(name + "_manual_script.format")["tags"]], [[False] * 3, True]),
            expect_equal("only the targets of a build script that its checks cover are tagged as checked", ["dx-has-checks" in native.existing_rule(name + "_script" + suffix)["tags"] for suffix in ["", "_", "-"]], [True, True, False]),
            expect_equal("//... skips the checks of a browser test its user made manual", _tagged(name + "_web_unit", "dx-manual-owner"), [True] * 3),
            expect_equal("the fuzz and bench checks are found by the public name", [_tagged(name + public + "_bin", "dx-public-" + name + public) for public in ["_fuzz", "_bench"]], [[True] * 3] * 2),
        ],
    )
    native.test_suite(name = name, tests = tests)
