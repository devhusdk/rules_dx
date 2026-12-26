"""The check rules of the public C, C++ and Objective-C macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":cc.bzl", _C_MEMBER = "C_MEMBER")

visibility(["//cc/private"])

_MEMBERS = [_C_MEMBER, _TEXT_MEMBER]

_cc_format_aspect = dx_check_aspect("format", _MEMBERS)
_cc_lint_aspect = dx_check_aspect("lint", _MEMBERS)
_cc_typecheck_aspect = dx_check_aspect("typecheck", _MEMBERS)

_cc_format_check = dx_check_rule("format", _cc_format_aspect)
_cc_lint_check = dx_check_rule("lint", _cc_lint_aspect)
_cc_typecheck_check = dx_check_rule("typecheck", _cc_typecheck_aspect)

CC_CHECKS = {
    "format": _cc_format_check,
    "lint": _cc_lint_check,
    "typecheck": _cc_typecheck_check,
}
