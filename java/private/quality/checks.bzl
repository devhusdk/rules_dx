"""The check rules of the java macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":jvm.bzl", "JAVA_MEMBER")

visibility(["//core/quality", "//java/private"])

JAVA_MEMBERS = [JAVA_MEMBER, _TEXT_MEMBER]

_java_format_aspect = dx_check_aspect("format", JAVA_MEMBERS)
_java_lint_aspect = dx_check_aspect("lint", JAVA_MEMBERS)
_java_typecheck_aspect = dx_check_aspect("typecheck", JAVA_MEMBERS)

_java_format_check = dx_check_rule("format", _java_format_aspect)
_java_lint_check = dx_check_rule("lint", _java_lint_aspect)
_java_typecheck_check = dx_check_rule("typecheck", _java_typecheck_aspect)

JAVA_CHECKS = {
    "format": _java_format_check,
    "lint": _java_lint_check,
    "typecheck": _java_typecheck_check,
}
