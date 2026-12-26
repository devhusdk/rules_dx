"""The check rules of the csharp_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//dotnet/private/quality:dotnet.bzl", _DOTNET_MEMBER = "MEMBER")

visibility(["//csharp/private"])

CSHARP_SOURCE_SPECS = [("csharp", "cs")]

_CSHARP_MEMBERS = [_DOTNET_MEMBER, _TEXT_MEMBER]

_csharp_format_aspect = dx_check_aspect("format", _CSHARP_MEMBERS, CSHARP_SOURCE_SPECS)
_csharp_lint_aspect = dx_check_aspect("lint", _CSHARP_MEMBERS, CSHARP_SOURCE_SPECS)
_csharp_typecheck_aspect = dx_check_aspect("typecheck", _CSHARP_MEMBERS, CSHARP_SOURCE_SPECS)

_csharp_format_check = dx_check_rule("format", _csharp_format_aspect)
_csharp_lint_check = dx_check_rule("lint", _csharp_lint_aspect)
_csharp_typecheck_check = dx_check_rule("typecheck", _csharp_typecheck_aspect)

CSHARP_CHECKS = {
    "format": _csharp_format_check,
    "lint": _csharp_lint_check,
    "typecheck": _csharp_typecheck_check,
}
