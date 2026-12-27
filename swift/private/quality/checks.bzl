"""The check rules of the swift_* rules."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//swift/private:source_specs.bzl", "SWIFT_AND_C_SOURCE_SPECS", "SWIFT_SOURCE_SPECS")
load(":swift.bzl", _SWIFT_MEMBER = "MEMBER")

visibility(["//swift/private"])

_SWIFT_MEMBERS = [_SWIFT_MEMBER, _TEXT_MEMBER]
_SWIFT_AND_C_MEMBERS = _SWIFT_MEMBERS + [_CC_MEMBER]

_swift_format_aspect = dx_check_aspect("format", _SWIFT_MEMBERS, SWIFT_SOURCE_SPECS)
_swift_lint_aspect = dx_check_aspect("lint", _SWIFT_MEMBERS, SWIFT_SOURCE_SPECS)
_swift_typecheck_aspect = dx_check_aspect("typecheck", _SWIFT_MEMBERS, SWIFT_SOURCE_SPECS)

_swift_format_check = dx_check_rule("format", _swift_format_aspect)
_swift_lint_check = dx_check_rule("lint", _swift_lint_aspect)
_swift_typecheck_check = dx_check_rule("typecheck", _swift_typecheck_aspect)

_swift_and_c_format_aspect = dx_check_aspect("format", _SWIFT_AND_C_MEMBERS, SWIFT_AND_C_SOURCE_SPECS)
_swift_and_c_lint_aspect = dx_check_aspect("lint", _SWIFT_AND_C_MEMBERS, SWIFT_AND_C_SOURCE_SPECS)
_swift_and_c_typecheck_aspect = dx_check_aspect("typecheck", _SWIFT_AND_C_MEMBERS, SWIFT_AND_C_SOURCE_SPECS)

_swift_and_c_format_check = dx_check_rule("format", _swift_and_c_format_aspect)
_swift_and_c_lint_check = dx_check_rule("lint", _swift_and_c_lint_aspect)
_swift_and_c_typecheck_check = dx_check_rule("typecheck", _swift_and_c_typecheck_aspect)

SWIFT_CHECKS = {
    "format": _swift_format_check,
    "lint": _swift_lint_check,
    "typecheck": _swift_typecheck_check,
}

_SWIFT_AND_C_CHECKS = {
    "format": _swift_and_c_format_check,
    "lint": _swift_and_c_lint_check,
    "typecheck": _swift_and_c_typecheck_check,
}

def swift_library_checks(hdrs):
    """Returns the check rule of each kind for a library with these hdrs, with the C and C++ tools when it has any."""
    return _SWIFT_AND_C_CHECKS if hdrs else SWIFT_CHECKS
