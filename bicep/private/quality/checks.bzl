"""The check rules of bicep_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":bicep.bzl", _BICEP_MEMBER = "MEMBER")

visibility(["//bicep/private"])

BICEP_SOURCE_SPECS = [("bicep", ["bicep", "bicepparam"])]

_BICEP_MEMBERS = [_BICEP_MEMBER, _TEXT_MEMBER]

_bicep_format_aspect = dx_check_aspect("format", _BICEP_MEMBERS, BICEP_SOURCE_SPECS)
_bicep_lint_aspect = dx_check_aspect("lint", _BICEP_MEMBERS, BICEP_SOURCE_SPECS)
_bicep_typecheck_aspect = dx_check_aspect("typecheck", _BICEP_MEMBERS, BICEP_SOURCE_SPECS)

_bicep_format_check = dx_check_rule("format", _bicep_format_aspect)
_bicep_lint_check = dx_check_rule("lint", _bicep_lint_aspect)
_bicep_typecheck_check = dx_check_rule("typecheck", _bicep_typecheck_aspect)

BICEP_CHECKS = {
    "format": _bicep_format_check,
    "lint": _bicep_lint_check,
    "typecheck": _bicep_typecheck_check,
}
