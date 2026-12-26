"""Tests of the dx_quality bundles; the only BUILD-visible loader of @dx_quality."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect", "real_rust_lint_aspect")
load(":bundle_repo.bzl", "bundle_members", "bundles_bzl", "quality_set", "quality_set_error")
load(":bundle_tests.bzl", "FORMAT_ROWS", "LINT_ROWS", "bundle_rows_test")
load(":bundles.bzl", "format", "lint", "members")
load(":families/core.bzl", "real_format_aspect", "real_lint_aspect")
load(":families/text.bzl", "real_text_lint_aspect")

visibility(["//core/quality/tests/dx_quality"])

_MEMBERS = {
    "rust": {"bzl": "@rules_dx//rust/private/quality:rust.bzl", "capabilities": ["format", "lint", "typecheck"]},
    "text": {"bzl": "@rules_dx//core/quality:families/text.bzl", "capabilities": ["lint"]},
    "toml": {"bzl": "@rules_dx//core/quality:families/core.bzl", "capabilities": ["format", "lint"]},
    "yaml": {"bzl": "@rules_dx//core/quality:families/core.bzl", "capabilities": ["lint"]},
    "bare": {"bzl": "@rules_dx//android/private/quality:android_sdk.bzl", "capabilities": []},
    "biome": {"bzl": "@rules_dx//core/quality:families/core.bzl", "capabilities": ["format", "lint"], "member": "BIOME_MEMBER"},
}

_HEAD = '"""Quality bundles of DX_QUALITY_SET=rust,text."""\n\nload("@rules_dx//core/quality:real_core.bzl", "real_make_bundle_aspect", "real_make_guard_aspect")\n'

_RUST_TEXT = _HEAD + """load("@rules_dx//rust/private/quality:rust.bzl", _member_0 = "MEMBER")
load("@rules_dx//core/quality:families/text.bzl", _member_1 = "MEMBER")

members = [_member_0, _member_1]

guard = real_make_guard_aspect(members)

format = real_make_bundle_aspect("format", [_member_0], guard, skip_tagged = True)

lint = real_make_bundle_aspect("lint", [_member_0, _member_1], guard, skip_tagged = True)

typecheck = real_make_bundle_aspect("typecheck", [_member_0], guard, skip_tagged = True)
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
        ],
    )

_SEPARATE = {
    "real_format": real_format_aspect,
    "real_lint": real_lint_aspect,
    "real_rust_format": real_rust_format_aspect,
    "real_rust_lint": real_rust_lint_aspect,
    "real_text_lint": real_text_lint_aspect,
}

def _shard(row):
    return row.split(" ")[1]

def _selected(rows):
    shards = {}
    for member in members:
        for name in member.shards if member.shards != None else member.cfg.shards.keys():
            shards[name] = True
    return [row for row in rows if _shard(row) in shards]

_FORMAT_ROWS = _selected(FORMAT_ROWS)

_LINT_ROWS = _selected(LINT_ROWS)

_separate_format_test = bundle_rows_test(_FORMAT_ROWS, [_SEPARATE[_shard(row)] for row in _FORMAT_ROWS])
_bundle_format_test = bundle_rows_test(_FORMAT_ROWS, [format], bundle = True)
_separate_lint_test = bundle_rows_test(_LINT_ROWS, [_SEPARATE[_shard(row)] for row in _LINT_ROWS])
_bundle_lint_test = bundle_rows_test(_LINT_ROWS, [lint], bundle = True)

def dx_quality_analysis_tests(name):
    """Instantiates the tests that the bundles of the --repo_env=DX_QUALITY_SET members match their separate members on the rows those members run."""
    target = "//core/quality/testdata:fixture_real_mixed"
    tests = []
    for (suffix, rows, separate, bundle) in [
        ("format", _FORMAT_ROWS, _separate_format_test, _bundle_format_test),
        ("lint", _LINT_ROWS, _separate_lint_test, _bundle_lint_test),
    ]:
        if rows:
            separate(name = name + "_separate_" + suffix, size = "small", target_under_test = target)
            bundle(name = name + "_bundle_" + suffix, size = "small", target_under_test = target)
            tests += [name + "_separate_" + suffix, name + "_bundle_" + suffix]
    native.test_suite(name = name, tests = tests)
