"""The check rules of the julia_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//julia/private:source_specs.bzl", "JULIA_SOURCE_SPECS")
load(":julia.bzl", _JULIA_MEMBER = "MEMBER")

visibility(["//julia/private"])

_JULIA_MEMBERS = [_JULIA_MEMBER, _TEXT_MEMBER]

_julia_format_aspect = dx_check_aspect("format", _JULIA_MEMBERS, JULIA_SOURCE_SPECS)
_julia_lint_aspect = dx_check_aspect("lint", _JULIA_MEMBERS, JULIA_SOURCE_SPECS)
_julia_typecheck_aspect = dx_check_aspect("typecheck", _JULIA_MEMBERS, JULIA_SOURCE_SPECS)

_julia_format_check = dx_check_rule("format", _julia_format_aspect)
_julia_lint_check = dx_check_rule("lint", _julia_lint_aspect)
_julia_typecheck_check = dx_check_rule("typecheck", _julia_typecheck_aspect)

JULIA_CHECKS = {
    "format": _julia_format_check,
    "lint": _julia_lint_check,
    "typecheck": _julia_typecheck_check,
}
