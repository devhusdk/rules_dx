"""Tests that a check target gives the results its target would get from the bundles, which then skip that target."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("//core:failure_test.bzl", "failure_test")
load("//core:wrapper.bzl", "dx_declare_checked")
load("//core/testing:defs.bzl", "target_test")
load("//rust/private/quality:rust.bzl", _RUST_MEMBER = "MEMBER")
load(":checks.bzl", "dx_check_aspect", "dx_check_rule")
load(":families/core.bzl", _CORE_MEMBER = "MEMBER")
load(":families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":fixtures.bzl", "real_source_target")
load(":real_core.bzl", "real_make_bundle_aspect", "real_make_guard_aspect")

visibility(["//core/quality/..."])

_MEMBERS = [_CORE_MEMBER, _RUST_MEMBER, _TEXT_MEMBER]

_format_check_aspect = dx_check_aspect("format", _MEMBERS)
_lint_check_aspect = dx_check_aspect("lint", _MEMBERS)
_typecheck_check_aspect = dx_check_aspect("typecheck", _MEMBERS)

_format_check = dx_check_rule("format", _format_check_aspect)
_lint_check = dx_check_rule("lint", _lint_check_aspect)
_typecheck_check = dx_check_rule("typecheck", _typecheck_check_aspect)

_CHECKS = {"format": _format_check, "lint": _lint_check, "typecheck": _typecheck_check}

_text_format_check_aspect = dx_check_aspect("format", [_TEXT_MEMBER])
_text_format_check = dx_check_rule("format", _text_format_check_aspect)

_GUARD = real_make_guard_aspect(_MEMBERS)
_FORMAT_BUNDLE = real_make_bundle_aspect("format", _MEMBERS, _GUARD, skip_tagged = True)
_LINT_BUNDLE = real_make_bundle_aspect("lint", _MEMBERS, _GUARD, skip_tagged = True)

_GROUPS = ["dx_inputs", "dx_link_requests", "dx_results", "dx_results_unsafe", "dx_skips", "dx_unrecognized"]

def _results_test(want, groups = _GROUPS, builds_nothing = False, **kwargs):
    """Makes a test of the result files of a target, of the output groups it has and of whether it builds files of its own."""

    def _check(env, target):
        found = target[OutputGroupInfo] if OutputGroupInfo in target else {}
        results = found["dx_results"].to_list() if "dx_results" in found else []
        asserts.equals(env, want, sorted([f.basename for f in results]))
        asserts.equals(env, groups, [group for group in _GROUPS if group in found])
        if builds_nothing:
            asserts.equals(env, [], target[DefaultInfo].files.to_list())

    return target_test(_check, **kwargs)

_OWNER = "checks_analysis_owner"
_CRATE = "checks_analysis_crate"

_LINT_RESULTS = [_OWNER + "-real-lint-rust.pb", _OWNER + "-real-lint-text.pb"]

_owner_format_test = _results_test([_OWNER + "-real-format-rust.pb"])
_owner_lint_test = _results_test(_LINT_RESULTS, builds_nothing = True)
_owner_typecheck_test = _results_test([_OWNER + "-real-typecheck-rust.pb"])
_crate_format_test = _results_test([_CRATE + "-real-format-rust.pb"])
_empty_test = _results_test([])
_bundle_skips_test = _results_test([], groups = [], extra_target_under_test_aspects = [_LINT_BUNDLE])
_bundle_leaves_crate_test = _results_test([], extra_target_under_test_aspects = [_FORMAT_BUNDLE])
_bundle_leaves_check_test = _results_test(_LINT_RESULTS, extra_target_under_test_aspects = [_LINT_BUNDLE])

def checks_analysis_tests(name):
    """Instantiates the tests over one owner of sources, one plain crate with a test, and checks that lack a tool."""
    sources = ["//core/quality/testdata:plain"]
    if [name + "_owner", name + "_crate"] != [_OWNER, _CRATE]:
        fail("checks_analysis_tests: the expected result files are those of the name checks_analysis")
    dx_declare_checked(real_source_target, name = _OWNER, checks = _CHECKS, rust_srcs = sources, tags = ["manual"])
    dx_declare_checked(rust_library, name = _CRATE, checks = _CHECKS, srcs = sources, edition = "2021", tags = ["manual"])
    rust_test(name = name + "_raw", crate = ":" + _CRATE, edition = "2021", tags = ["manual"])
    for case, target in {
        "empty": "//core/quality/testdata:fixture_real_text",
        "owned": ":" + _OWNER,
        "plain": "//core/quality/testdata:fixture_unrecognized_js",
    }.items():
        _text_format_check(name = name + "_" + case + "_check", owner = name + "_" + case, tags = ["manual"], target = target)
    cases = {
        "bundle_leaves_check": (_bundle_leaves_check_test, _OWNER + ".lint"),
        "bundle_leaves_crate": (_bundle_leaves_crate_test, name + "_raw"),
        "bundle_skips_owner": (_bundle_skips_test, _OWNER),
        "crate_format": (_crate_format_test, _CRATE + ".format"),
        "empty_kind": (_empty_test, name + "_empty_check"),
        "owner_format": (_owner_format_test, _OWNER + ".format"),
        "owner_lint": (_owner_lint_test, _OWNER + ".lint"),
        "owner_typecheck": (_owner_typecheck_test, _OWNER + ".typecheck"),
    }
    for case, (test, target) in cases.items():
        test(name = name + "_" + case, size = "small", target_under_test = ":" + target)
    failures = {
        "owned": "the policy selects rustfmt for core/quality/testdata/clean.rs, but no member of the format check runs it",
        "plain": "the policy selects biome for core/quality/testdata/real_dirty.js, but no member of the format check runs it",
    }
    for case, problem in failures.items():
        failure_test(name = name + "_lacks_tool_" + case, expected_failure_substring = problem, target = ":" + name + "_" + case + "_check")
    native.test_suite(name = name, tests = [":" + name + "_" + case for case in cases] + [":" + name + "_lacks_tool_" + case for case in failures])
