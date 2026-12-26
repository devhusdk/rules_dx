"""The check rules of thrift_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":thrift.bzl", _THRIFT_MEMBER = "MEMBER")

visibility(["//thrift/private"])

THRIFT_SOURCE_SPECS = [("thrift", ["thrift"])]

_THRIFT_MEMBERS = [_THRIFT_MEMBER, _TEXT_MEMBER]

_thrift_format_aspect = dx_check_aspect("format", _THRIFT_MEMBERS, THRIFT_SOURCE_SPECS)
_thrift_lint_aspect = dx_check_aspect("lint", _THRIFT_MEMBERS, THRIFT_SOURCE_SPECS)
_thrift_typecheck_aspect = dx_check_aspect("typecheck", _THRIFT_MEMBERS, THRIFT_SOURCE_SPECS)

_thrift_format_check = dx_check_rule("format", _thrift_format_aspect)
_thrift_lint_check = dx_check_rule("lint", _thrift_lint_aspect)
_thrift_typecheck_check = dx_check_rule("typecheck", _thrift_typecheck_aspect)

THRIFT_CHECKS = {
    "format": _thrift_format_check,
    "lint": _thrift_lint_check,
    "typecheck": _thrift_typecheck_check,
}
