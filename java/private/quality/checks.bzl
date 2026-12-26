"""The check rules of the java macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":jvm.bzl", _JAVA_MEMBER = "MEMBER")

visibility(["//java/private"])

JAVA_SOURCE_SPECS = [("java", "java")]

_JAVA_MEMBERS = [_JAVA_MEMBER, _TEXT_MEMBER]

_java_format_aspect = dx_check_aspect("format", _JAVA_MEMBERS, JAVA_SOURCE_SPECS)
_java_lint_aspect = dx_check_aspect("lint", _JAVA_MEMBERS, JAVA_SOURCE_SPECS)
_java_typecheck_aspect = dx_check_aspect("typecheck", _JAVA_MEMBERS, JAVA_SOURCE_SPECS)

_java_format_check = dx_check_rule("format", _java_format_aspect)
_java_lint_check = dx_check_rule("lint", _java_lint_aspect)
_java_typecheck_check = dx_check_rule("typecheck", _java_typecheck_aspect)

JAVA_CHECKS = {
    "format": _java_format_check,
    "lint": _java_lint_check,
    "typecheck": _java_typecheck_check,
}
