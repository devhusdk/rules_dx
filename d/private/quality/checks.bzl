"""The check rules of the d_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":d.bzl", _D_MEMBER = "MEMBER")

visibility(["//d/private"])

D_SOURCE_SPECS = [("d", "d")]

_D_MEMBERS = [_D_MEMBER, _TEXT_MEMBER]

_d_format_aspect = dx_check_aspect("format", _D_MEMBERS, D_SOURCE_SPECS)
_d_lint_aspect = dx_check_aspect("lint", _D_MEMBERS, D_SOURCE_SPECS)
_d_typecheck_aspect = dx_check_aspect("typecheck", _D_MEMBERS, D_SOURCE_SPECS)

_d_format_check = dx_check_rule("format", _d_format_aspect)
_d_lint_check = dx_check_rule("lint", _d_lint_aspect)
_d_typecheck_check = dx_check_rule("typecheck", _d_typecheck_aspect)

D_CHECKS = {
    "format": _d_format_check,
    "lint": _d_lint_check,
    "typecheck": _d_typecheck_check,
}
