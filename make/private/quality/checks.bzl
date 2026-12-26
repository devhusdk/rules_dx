"""The check rules of make_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//make/private:library.bzl", "MAKE")
load(":make.bzl", _MAKE_MEMBER = "MEMBER")

visibility(["//make/private"])

_MAKE_SPECS = [(MAKE,)]

_MAKE_MEMBERS = [_MAKE_MEMBER, _TEXT_MEMBER]

_make_format_aspect = dx_check_aspect("format", _MAKE_MEMBERS, _MAKE_SPECS)
_make_lint_aspect = dx_check_aspect("lint", _MAKE_MEMBERS, _MAKE_SPECS)
_make_typecheck_aspect = dx_check_aspect("typecheck", _MAKE_MEMBERS, _MAKE_SPECS)

_make_format_check = dx_check_rule("format", _make_format_aspect)
_make_lint_check = dx_check_rule("lint", _make_lint_aspect)
_make_typecheck_check = dx_check_rule("typecheck", _make_typecheck_aspect)

MAKE_CHECKS = {
    "format": _make_format_check,
    "lint": _make_lint_check,
    "typecheck": _make_typecheck_check,
}
