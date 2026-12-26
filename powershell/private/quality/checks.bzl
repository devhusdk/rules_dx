"""The check rules of the powershell_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":powershell.bzl", _POWERSHELL_MEMBER = "MEMBER")

visibility(["//core/quality", "//powershell/private"])

POWERSHELL_MEMBERS = [_POWERSHELL_MEMBER, _TEXT_MEMBER]

_powershell_format_aspect = dx_check_aspect("format", POWERSHELL_MEMBERS)
_powershell_lint_aspect = dx_check_aspect("lint", POWERSHELL_MEMBERS)
_powershell_typecheck_aspect = dx_check_aspect("typecheck", POWERSHELL_MEMBERS)

_powershell_format_check = dx_check_rule("format", _powershell_format_aspect)
_powershell_lint_check = dx_check_rule("lint", _powershell_lint_aspect)
_powershell_typecheck_check = dx_check_rule("typecheck", _powershell_typecheck_aspect)

POWERSHELL_CHECKS = {
    "format": _powershell_format_check,
    "lint": _powershell_lint_check,
    "typecheck": _powershell_typecheck_check,
}
