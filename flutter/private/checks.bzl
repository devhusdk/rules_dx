"""The check rules of the flutter_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//dart/private/quality:checks.bzl", "DART_SOURCE_SPECS")
load("//dart/private/quality:dart.bzl", _DART_MEMBER = "MEMBER")

visibility(["//flutter/private"])

_FLUTTER_MEMBERS = [_DART_MEMBER, _TEXT_MEMBER]

_flutter_format_aspect = dx_check_aspect("format", _FLUTTER_MEMBERS, DART_SOURCE_SPECS)
_flutter_lint_aspect = dx_check_aspect("lint", _FLUTTER_MEMBERS, DART_SOURCE_SPECS)
_flutter_typecheck_aspect = dx_check_aspect("typecheck", _FLUTTER_MEMBERS, DART_SOURCE_SPECS)

_flutter_format_check = dx_check_rule("format", _flutter_format_aspect)
_flutter_lint_check = dx_check_rule("lint", _flutter_lint_aspect)
_flutter_typecheck_check = dx_check_rule("typecheck", _flutter_typecheck_aspect)

FLUTTER_CHECKS = {
    "format": _flutter_format_check,
    "lint": _flutter_lint_check,
    "typecheck": _flutter_typecheck_check,
}
