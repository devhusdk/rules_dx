"""The check rules of the fsharp_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//dotnet/private/quality:dotnet.bzl", _DOTNET_MEMBER = "MEMBER")

visibility(["//fsharp/private"])

FSHARP_SOURCE_SPECS = [("fsharp", ["fs", "fsi"])]

_FSHARP_MEMBERS = [_DOTNET_MEMBER, _TEXT_MEMBER]

_fsharp_format_aspect = dx_check_aspect("format", _FSHARP_MEMBERS, FSHARP_SOURCE_SPECS)
_fsharp_lint_aspect = dx_check_aspect("lint", _FSHARP_MEMBERS, FSHARP_SOURCE_SPECS)
_fsharp_typecheck_aspect = dx_check_aspect("typecheck", _FSHARP_MEMBERS, FSHARP_SOURCE_SPECS)

_fsharp_format_check = dx_check_rule("format", _fsharp_format_aspect)
_fsharp_lint_check = dx_check_rule("lint", _fsharp_lint_aspect)
_fsharp_typecheck_check = dx_check_rule("typecheck", _fsharp_typecheck_aspect)

FSHARP_CHECKS = {
    "format": _fsharp_format_check,
    "lint": _fsharp_lint_check,
    "typecheck": _fsharp_typecheck_check,
}
