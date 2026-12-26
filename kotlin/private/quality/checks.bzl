"""The check rules of the kotlin macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//java/private/quality:jvm.bzl", "JAVA_MEMBER")
load(":kotlin.bzl", _KOTLIN_MEMBER = "MEMBER")

visibility(["//core/quality", "//kotlin/private"])

KOTLIN_MEMBERS = [_KOTLIN_MEMBER, JAVA_MEMBER, _TEXT_MEMBER]

_kotlin_format_aspect = dx_check_aspect("format", KOTLIN_MEMBERS)
_kotlin_lint_aspect = dx_check_aspect("lint", KOTLIN_MEMBERS)
_kotlin_typecheck_aspect = dx_check_aspect("typecheck", KOTLIN_MEMBERS)

_kotlin_format_check = dx_check_rule("format", _kotlin_format_aspect)
_kotlin_lint_check = dx_check_rule("lint", _kotlin_lint_aspect)
_kotlin_typecheck_check = dx_check_rule("typecheck", _kotlin_typecheck_aspect)

KOTLIN_CHECKS = {
    "format": _kotlin_format_check,
    "lint": _kotlin_lint_check,
    "typecheck": _kotlin_typecheck_check,
}
