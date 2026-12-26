"""The check rules of the scala macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//java/private/quality:jvm.bzl", _JAVA_MEMBER = "MEMBER")
load(":scala.bzl", _SCALA_MEMBER = "MEMBER")

visibility(["//scala/private"])

SCALA_SOURCE_SPECS = [("scala", "scala"), ("java", "java")]

_SCALA_MEMBERS = [_SCALA_MEMBER, _JAVA_MEMBER, _TEXT_MEMBER]

_scala_format_aspect = dx_check_aspect("format", _SCALA_MEMBERS, SCALA_SOURCE_SPECS)
_scala_lint_aspect = dx_check_aspect("lint", _SCALA_MEMBERS, SCALA_SOURCE_SPECS)
_scala_typecheck_aspect = dx_check_aspect("typecheck", _SCALA_MEMBERS, SCALA_SOURCE_SPECS)

_scala_format_check = dx_check_rule("format", _scala_format_aspect)
_scala_lint_check = dx_check_rule("lint", _scala_lint_aspect)
_scala_typecheck_check = dx_check_rule("typecheck", _scala_typecheck_aspect)

SCALA_CHECKS = {
    "format": _scala_format_check,
    "lint": _scala_lint_check,
    "typecheck": _scala_typecheck_check,
}
