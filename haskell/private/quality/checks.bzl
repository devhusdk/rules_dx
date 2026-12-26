"""The check rules of the haskell_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":haskell.bzl", _HASKELL_MEMBER = "MEMBER")

visibility(["//haskell/private"])

HASKELL_SOURCE_SPECS = [("haskell", ["hs"])]

_HASKELL_MEMBERS = [_HASKELL_MEMBER, _TEXT_MEMBER]

_haskell_format_aspect = dx_check_aspect("format", _HASKELL_MEMBERS, HASKELL_SOURCE_SPECS)
_haskell_lint_aspect = dx_check_aspect("lint", _HASKELL_MEMBERS, HASKELL_SOURCE_SPECS)
_haskell_typecheck_aspect = dx_check_aspect("typecheck", _HASKELL_MEMBERS, HASKELL_SOURCE_SPECS)

_haskell_format_check = dx_check_rule("format", _haskell_format_aspect)
_haskell_lint_check = dx_check_rule("lint", _haskell_lint_aspect)
_haskell_typecheck_check = dx_check_rule("typecheck", _haskell_typecheck_aspect)

HASKELL_CHECKS = {
    "format": _haskell_format_check,
    "lint": _haskell_lint_check,
    "typecheck": _haskell_typecheck_check,
}
