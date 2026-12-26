"""The check rules of the scala macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//java/private/quality:jvm.bzl", "JAVA_MEMBER")
load(":scala.bzl", _SCALA_MEMBER = "MEMBER")

visibility(["//core/quality", "//scala/private"])

SCALA_MEMBERS = [_SCALA_MEMBER, JAVA_MEMBER, _TEXT_MEMBER]

_scala_format_aspect = dx_check_aspect("format", SCALA_MEMBERS)
_scala_lint_aspect = dx_check_aspect("lint", SCALA_MEMBERS)
_scala_typecheck_aspect = dx_check_aspect("typecheck", SCALA_MEMBERS)

_scala_format_check = dx_check_rule("format", _scala_format_aspect)
_scala_lint_check = dx_check_rule("lint", _scala_lint_aspect)
_scala_typecheck_check = dx_check_rule("typecheck", _scala_typecheck_aspect)

SCALA_CHECKS = {
    "format": _scala_format_check,
    "lint": _scala_lint_check,
    "typecheck": _scala_typecheck_check,
}
