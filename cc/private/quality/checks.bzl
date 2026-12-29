"""The check rules of the public C, C++ and Objective-C macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:sources.bzl", "UPSTREAM_CC_CLASS_EXTENSIONS")
load(":cc.bzl", _CC_MEMBER = "MEMBER")

visibility(["//apple/private/...", "//cc/private", "//javascript/private", "//python/private"])

CC_SOURCE_SPECS = [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("c", "cpp")]

CC_AND_OBJC_SOURCE_SPECS = CC_SOURCE_SPECS + [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("objc", "objcpp")]

_MEMBERS = [_CC_MEMBER, _TEXT_MEMBER]

_cc_format_aspect = dx_check_aspect("format", _MEMBERS, CC_AND_OBJC_SOURCE_SPECS)
_cc_lint_aspect = dx_check_aspect("lint", _MEMBERS, CC_AND_OBJC_SOURCE_SPECS)
_cc_typecheck_aspect = dx_check_aspect("typecheck", _MEMBERS, CC_AND_OBJC_SOURCE_SPECS)

_cc_format_check = dx_check_rule("format", _cc_format_aspect)
_cc_lint_check = dx_check_rule("lint", _cc_lint_aspect)
_cc_typecheck_check = dx_check_rule("typecheck", _cc_typecheck_aspect)

CC_CHECKS = {
    "format": _cc_format_check,
    "lint": _cc_lint_check,
    "typecheck": _cc_typecheck_check,
}
