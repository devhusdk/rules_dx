"""The check rules of the python_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":python.bzl", _PYTHON_MEMBER = "MEMBER")

visibility(["//core/quality", "//python/private"])

PYTHON_MEMBERS = [_PYTHON_MEMBER, _TEXT_MEMBER]

_python_format_aspect = dx_check_aspect("format", PYTHON_MEMBERS)
_python_lint_aspect = dx_check_aspect("lint", PYTHON_MEMBERS)
_python_typecheck_aspect = dx_check_aspect("typecheck", PYTHON_MEMBERS)

_python_format_check = dx_check_rule("format", _python_format_aspect)
_python_lint_check = dx_check_rule("lint", _python_lint_aspect)
_python_typecheck_check = dx_check_rule("typecheck", _python_typecheck_aspect)

PYTHON_CHECKS = {
    "format": _python_format_check,
    "lint": _python_lint_check,
    "typecheck": _python_typecheck_check,
}
