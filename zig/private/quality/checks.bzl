"""The check rules of the zig_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":zig.bzl", _ZIG_MEMBER = "MEMBER")

visibility(["//zig/private"])

ZIG_SOURCE_SPECS = [("zig", "zig")]

_ZIG_MEMBERS = [_ZIG_MEMBER, _TEXT_MEMBER]

_zig_format_aspect = dx_check_aspect("format", _ZIG_MEMBERS, ZIG_SOURCE_SPECS)
_zig_lint_aspect = dx_check_aspect("lint", _ZIG_MEMBERS, ZIG_SOURCE_SPECS)
_zig_typecheck_aspect = dx_check_aspect("typecheck", _ZIG_MEMBERS, ZIG_SOURCE_SPECS)

_zig_format_check = dx_check_rule("format", _zig_format_aspect)
_zig_lint_check = dx_check_rule("lint", _zig_lint_aspect)
_zig_typecheck_check = dx_check_rule("typecheck", _zig_typecheck_aspect)

ZIG_CHECKS = {
    "format": _zig_format_check,
    "lint": _zig_lint_check,
    "typecheck": _zig_typecheck_check,
}
