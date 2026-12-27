"""The check rules of the zig_* rules."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:sources.bzl", "UPSTREAM_CC_CLASS_EXTENSIONS")
load(":zig.bzl", _ZIG_MEMBER = "MEMBER")

visibility(["//zig/private"])

_ZIG_SOURCE_SPECS = [("zig", "zig")]

ZIG_AND_C_SOURCE_SPECS = _ZIG_SOURCE_SPECS + [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("c", "cpp")]

_ZIG_MEMBERS = [_ZIG_MEMBER, _TEXT_MEMBER]
_ZIG_AND_C_MEMBERS = _ZIG_MEMBERS + [_CC_MEMBER]

_zig_format_aspect = dx_check_aspect("format", _ZIG_MEMBERS, _ZIG_SOURCE_SPECS)
_zig_lint_aspect = dx_check_aspect("lint", _ZIG_MEMBERS, _ZIG_SOURCE_SPECS)
_zig_typecheck_aspect = dx_check_aspect("typecheck", _ZIG_MEMBERS, _ZIG_SOURCE_SPECS)

_zig_format_check = dx_check_rule("format", _zig_format_aspect)
_zig_lint_check = dx_check_rule("lint", _zig_lint_aspect)
_zig_typecheck_check = dx_check_rule("typecheck", _zig_typecheck_aspect)

_zig_and_c_format_aspect = dx_check_aspect("format", _ZIG_AND_C_MEMBERS, ZIG_AND_C_SOURCE_SPECS)
_zig_and_c_lint_aspect = dx_check_aspect("lint", _ZIG_AND_C_MEMBERS, ZIG_AND_C_SOURCE_SPECS)
_zig_and_c_typecheck_aspect = dx_check_aspect("typecheck", _ZIG_AND_C_MEMBERS, ZIG_AND_C_SOURCE_SPECS)

_zig_and_c_format_check = dx_check_rule("format", _zig_and_c_format_aspect)
_zig_and_c_lint_check = dx_check_rule("lint", _zig_and_c_lint_aspect)
_zig_and_c_typecheck_check = dx_check_rule("typecheck", _zig_and_c_typecheck_aspect)

_ZIG_CHECKS = {
    "format": _zig_format_check,
    "lint": _zig_lint_check,
    "typecheck": _zig_typecheck_check,
}

_ZIG_AND_C_CHECKS = {
    "format": _zig_and_c_format_check,
    "lint": _zig_and_c_lint_check,
    "typecheck": _zig_and_c_typecheck_check,
}

def zig_checks(c_files):
    """Returns the check rule of each kind for a target with these files that can be C or C++, with the tools of those languages when it has any."""
    return _ZIG_AND_C_CHECKS if c_files else _ZIG_CHECKS
