"""Tests of the dx_quality bundles; the only BUILD-visible loader of @dx_quality."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect", "real_rust_lint_aspect", "real_rust_typecheck_aspect")
load(":bundle_repo.bzl", "bundle_members", "bundles_bzl", "quality_set", "quality_set_error")
load(":bundle_tests.bzl", "FORMAT_ROWS", "LINT_ROWS", "TYPECHECK_ROWS", "bundle_rows_test")
load(":bundles.bzl", "check", "format", "lint")
load(":families/text.bzl", "real_text_lint_aspect")

visibility(["//core/quality/dx_quality_test/..."])

_MEMBERS = {
    "rust": {"bzl": "@rules_dx//rust/private/quality:rust.bzl", "capabilities": ["format", "lint", "typecheck"]},
    "text": {"bzl": "@rules_dx//core/quality:families/text.bzl", "capabilities": ["lint"]},
    "toml": {"bzl": "@rules_dx//core/quality:families/core.bzl", "capabilities": ["format", "lint"]},
    "yaml": {"bzl": "@rules_dx//core/quality:families/core.bzl", "capabilities": ["lint"]},
    "bare": {"bzl": "@rules_dx//android/private/quality:android_sdk.bzl", "capabilities": []},
    "biome": {"bzl": "@rules_dx//core/quality:families/core.bzl", "capabilities": ["format", "lint"], "member": "BIOME_MEMBER"},
}

_HEAD = '"""Quality bundles of DX_QUALITY_SET=rust,text."""\n\nload("@rules_dx//core/quality:real_core.bzl", "real_make_bundle_aspect")\n'

_RUST_TEXT = _HEAD + """load("@rules_dx//rust/private/quality:rust.bzl", _member_0 = "MEMBER")
load("@rules_dx//core/quality:families/text.bzl", _member_1 = "MEMBER")

format = real_make_bundle_aspect(["format"], [_member_0])

lint = real_make_bundle_aspect(["lint"], [_member_0, _member_1])

typecheck = real_make_bundle_aspect(["typecheck"], [_member_0])

check = real_make_bundle_aspect(["format", "lint", "typecheck"], [_member_0, _member_1])

check_format_lint = real_make_bundle_aspect(["format", "lint"], [_member_0, _member_1])

check_format_typecheck = real_make_bundle_aspect(["format", "typecheck"], [_member_0])

check_lint_typecheck = real_make_bundle_aspect(["lint", "typecheck"], [_member_0, _member_1])
"""

def dx_quality_unit_tests(name):
    """Instantiates the checks of the DX_QUALITY_SET parsing and the bundles.bzl rendering."""
    unset = "dx_quality: pass --repo_env=DX_QUALITY_SET=<family>[,<family>...] to name the families of the bundles; ids are bare, biome, rust, text, toml, yaml"
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("ids are trimmed and deduplicated", ["rust", "text"], quality_set(" rust, text,,rust ")),
            expect_equal("an unset value selects nothing", [], quality_set(None)),
            expect_equal("an unset set fails naming the flag", unset, quality_set_error(quality_set(None), _MEMBERS)),
            expect_equal("an empty set fails naming the flag", unset, quality_set_error(quality_set(" , "), _MEMBERS)),
            expect_equal("an unknown id fails naming the flag", "dx_quality: unknown family id nope in --repo_env=DX_QUALITY_SET; ids are bare, biome, rust, text, toml, yaml", quality_set_error(["rust", "nope"], _MEMBERS)),
            expect_equal("known ids pass", "", quality_set_error(["rust", "text"], _MEMBERS)),
            expect_equal("the error is one line", False, "\n" in quality_set_error([], _MEMBERS)),
            expect_equal("a two family set loads each member once and skips capabilities nobody has", _RUST_TEXT, bundles_bzl(["rust", "text"], _MEMBERS)),
            expect_equal("families of one bzl share one member", 1, bundles_bzl(["toml", "yaml"], _MEMBERS).count('= "MEMBER")')),
            expect_equal("a member symbol of a shared bzl loads beside its MEMBER", [("@rules_dx//core/quality:families/core.bzl", "MEMBER"), ("@rules_dx//core/quality:families/core.bzl", "BIOME_MEMBER")], bundle_members(["toml", "biome"], _MEMBERS)),
            expect_equal("a family without capabilities loads nothing", False, "android_sdk" in bundles_bzl(["rust", "bare"], _MEMBERS)),
            expect_equal("a capability nobody has is a failing stub", True, "def _no_typecheck_impl(target, ctx):\n    fail(\"DX_QUALITY_SET=text has no typecheck member\")" in bundles_bzl(["text"], _MEMBERS)),
            expect_equal("a check set with a capability nobody has is a failing stub", True, "def _no_check_impl(target, ctx):\n    fail(\"DX_QUALITY_SET=text has no format or typecheck member\")" in bundles_bzl(["text"], _MEMBERS)),
        ],
    )

_FORMAT_ROWS = [row for row in FORMAT_ROWS if " real_rust_format -> " in row]

_LINT_ROWS = [row for row in LINT_ROWS if " real_rust_lint -> " in row or " real_text_lint -> " in row]

_separate_format_test = bundle_rows_test(_FORMAT_ROWS, [real_rust_format_aspect])
_bundle_format_test = bundle_rows_test(_FORMAT_ROWS, [format], batches = 1)
_separate_lint_test = bundle_rows_test(_LINT_ROWS, [real_rust_lint_aspect, real_text_lint_aspect])
_bundle_lint_test = bundle_rows_test(_LINT_ROWS, [lint], batches = 1)

_CHECK_ROWS = sorted(_FORMAT_ROWS + _LINT_ROWS + [row for row in TYPECHECK_ROWS if " real_rust_typecheck -> " in row])

_separate_check_test = bundle_rows_test(_CHECK_ROWS, [real_rust_format_aspect, real_rust_lint_aspect, real_text_lint_aspect, real_rust_typecheck_aspect])
_bundle_check_test = bundle_rows_test(_CHECK_ROWS, [check], by_capability = True)

def dx_quality_analysis_tests(name):
    """Instantiates the tests that the bundles of a rust,text set match their separate members; run with --repo_env=DX_QUALITY_SET=rust,text."""
    target = "//core/quality/testdata:fixture_real_mixed"
    _separate_format_test(name = name + "_separate_format", target_under_test = target)
    _bundle_format_test(name = name + "_bundle_format", target_under_test = target)
    _separate_lint_test(name = name + "_separate_lint", target_under_test = target)
    _bundle_lint_test(name = name + "_bundle_lint", target_under_test = target)
    _separate_check_test(name = name + "_separate_check", target_under_test = target)
    _bundle_check_test(name = name + "_bundle_check", target_under_test = target)
    tests = ["_separate_format", "_bundle_format", "_separate_lint", "_bundle_lint", "_separate_check", "_bundle_check"]
    native.test_suite(name = name, tests = [name + test for test in tests])
