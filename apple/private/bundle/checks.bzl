"""The check rules of the public Apple macros."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//cc/private/quality:checks.bzl", "CC_AND_OBJC_SOURCE_SPECS")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")

visibility(["//apple/private/ios", "//apple/private/macos"])

_MEMBERS = [_CC_MEMBER, _TEXT_MEMBER]

_apple_format_aspect = dx_check_aspect("format", _MEMBERS, CC_AND_OBJC_SOURCE_SPECS)
_apple_lint_aspect = dx_check_aspect("lint", _MEMBERS, CC_AND_OBJC_SOURCE_SPECS)
_apple_typecheck_aspect = dx_check_aspect("typecheck", _MEMBERS, CC_AND_OBJC_SOURCE_SPECS)

_apple_format_check = dx_check_rule("format", _apple_format_aspect)
_apple_lint_check = dx_check_rule("lint", _apple_lint_aspect)
_apple_typecheck_check = dx_check_rule("typecheck", _apple_typecheck_aspect)

APPLE_CHECKS = {
    "format": _apple_format_check,
    "lint": _apple_lint_check,
    "typecheck": _apple_typecheck_check,
}
