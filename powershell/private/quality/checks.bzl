"""The check rules of the powershell_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":powershell.bzl", _POWERSHELL_MEMBER = "MEMBER")

visibility(["//powershell/private"])

POWERSHELL_SOURCE_SPECS = [("powershell", ["ps1", "psm1", "psd1"])]

_POWERSHELL_MEMBERS = [_POWERSHELL_MEMBER, _TEXT_MEMBER]

_powershell_format_aspect = dx_check_aspect("format", _POWERSHELL_MEMBERS, POWERSHELL_SOURCE_SPECS)
_powershell_lint_aspect = dx_check_aspect("lint", _POWERSHELL_MEMBERS, POWERSHELL_SOURCE_SPECS)
_powershell_typecheck_aspect = dx_check_aspect("typecheck", _POWERSHELL_MEMBERS, POWERSHELL_SOURCE_SPECS)

_powershell_format_check = dx_check_rule("format", _powershell_format_aspect)
_powershell_lint_check = dx_check_rule("lint", _powershell_lint_aspect)
_powershell_typecheck_check = dx_check_rule("typecheck", _powershell_typecheck_aspect)

POWERSHELL_CHECKS = {
    "format": _powershell_format_check,
    "lint": _powershell_lint_check,
    "typecheck": _powershell_typecheck_check,
}
