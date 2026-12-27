"""The check rules of the dart_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":dart.bzl", _DART_MEMBER = "MEMBER")

visibility(["//dart/private", "//dart/tests", "//flutter/private"])

DART_SOURCE_SPECS = [("dart", "dart")]

_DART_MEMBERS = [_DART_MEMBER, _TEXT_MEMBER]

_dart_format_aspect = dx_check_aspect("format", _DART_MEMBERS, DART_SOURCE_SPECS)
_dart_lint_aspect = dx_check_aspect("lint", _DART_MEMBERS, DART_SOURCE_SPECS)
_dart_typecheck_aspect = dx_check_aspect("typecheck", _DART_MEMBERS, DART_SOURCE_SPECS)

_dart_format_check = dx_check_rule("format", _dart_format_aspect)
_dart_lint_check = dx_check_rule("lint", _dart_lint_aspect)
_dart_typecheck_check = dx_check_rule("typecheck", _dart_typecheck_aspect)

DART_CHECKS = {
    "format": _dart_format_check,
    "lint": _dart_lint_check,
    "typecheck": _dart_typecheck_check,
}
