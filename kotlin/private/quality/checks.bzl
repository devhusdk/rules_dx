"""The check rules of the kotlin macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//java/private/quality:jvm.bzl", _JAVA_MEMBER = "MEMBER")
load(":kotlin.bzl", _KOTLIN_MEMBER = "MEMBER")

visibility(["//kotlin/private"])

KOTLIN_SOURCE_SPECS = [("kotlin", ["kt", "kts"]), ("java", "java")]

_KOTLIN_MEMBERS = [_KOTLIN_MEMBER, _JAVA_MEMBER, _TEXT_MEMBER]

_kotlin_format_aspect = dx_check_aspect("format", _KOTLIN_MEMBERS, KOTLIN_SOURCE_SPECS)
_kotlin_lint_aspect = dx_check_aspect("lint", _KOTLIN_MEMBERS, KOTLIN_SOURCE_SPECS)
_kotlin_typecheck_aspect = dx_check_aspect("typecheck", _KOTLIN_MEMBERS, KOTLIN_SOURCE_SPECS)

_kotlin_format_check = dx_check_rule("format", _kotlin_format_aspect)
_kotlin_lint_check = dx_check_rule("lint", _kotlin_lint_aspect)
_kotlin_typecheck_check = dx_check_rule("typecheck", _kotlin_typecheck_aspect)

KOTLIN_CHECKS = {
    "format": _kotlin_format_check,
    "lint": _kotlin_lint_check,
    "typecheck": _kotlin_typecheck_check,
}
