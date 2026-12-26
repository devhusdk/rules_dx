"""The check rules of the swift_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//swift/private:source_specs.bzl", "SWIFT_SOURCE_SPECS")
load(":swift.bzl", _SWIFT_MEMBER = "MEMBER")

visibility(["//swift/private"])

_SWIFT_MEMBERS = [_SWIFT_MEMBER, _TEXT_MEMBER]

_swift_format_aspect = dx_check_aspect("format", _SWIFT_MEMBERS, SWIFT_SOURCE_SPECS)
_swift_lint_aspect = dx_check_aspect("lint", _SWIFT_MEMBERS, SWIFT_SOURCE_SPECS)
_swift_typecheck_aspect = dx_check_aspect("typecheck", _SWIFT_MEMBERS, SWIFT_SOURCE_SPECS)

_swift_format_check = dx_check_rule("format", _swift_format_aspect)
_swift_lint_check = dx_check_rule("lint", _swift_lint_aspect)
_swift_typecheck_check = dx_check_rule("typecheck", _swift_typecheck_aspect)

SWIFT_CHECKS = {
    "format": _swift_format_check,
    "lint": _swift_lint_check,
    "typecheck": _swift_typecheck_check,
}
