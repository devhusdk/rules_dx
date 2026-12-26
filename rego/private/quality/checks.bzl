"""The check rules of rego_library and rego_test."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":rego.bzl", _REGO_MEMBER = "MEMBER")

visibility(["//rego/private"])

_REGO_MEMBERS = [_REGO_MEMBER, _TEXT_MEMBER]

_rego_format_aspect = dx_check_aspect("format", _REGO_MEMBERS)
_rego_lint_aspect = dx_check_aspect("lint", _REGO_MEMBERS)
_rego_typecheck_aspect = dx_check_aspect("typecheck", _REGO_MEMBERS)

_rego_format_check = dx_check_rule("format", _rego_format_aspect)
_rego_lint_check = dx_check_rule("lint", _rego_lint_aspect)
_rego_typecheck_check = dx_check_rule("typecheck", _rego_typecheck_aspect)

REGO_CHECKS = {
    "format": _rego_format_check,
    "lint": _rego_lint_check,
    "typecheck": _rego_typecheck_check,
}
