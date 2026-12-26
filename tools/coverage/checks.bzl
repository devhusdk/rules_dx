"""The check rules of sh_test."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/shell.bzl", _SHELL_MEMBER = "MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")

visibility("private")

SHELL_SOURCE_SPECS = [("shell", ["sh"])]

_SH_MEMBERS = [_SHELL_MEMBER, _TEXT_MEMBER]

_sh_format_aspect = dx_check_aspect("format", _SH_MEMBERS, SHELL_SOURCE_SPECS)
_sh_lint_aspect = dx_check_aspect("lint", _SH_MEMBERS, SHELL_SOURCE_SPECS)
_sh_typecheck_aspect = dx_check_aspect("typecheck", _SH_MEMBERS, SHELL_SOURCE_SPECS)

_sh_format_check = dx_check_rule("format", _sh_format_aspect)
_sh_lint_check = dx_check_rule("lint", _sh_lint_aspect)
_sh_typecheck_check = dx_check_rule("typecheck", _sh_typecheck_aspect)

SH_CHECKS = {
    "format": _sh_format_check,
    "lint": _sh_lint_check,
    "typecheck": _sh_typecheck_check,
}
