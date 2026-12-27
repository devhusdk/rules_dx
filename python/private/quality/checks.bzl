"""The check rules of the python_* macros."""

load("@rules_py//py/private:transitions.bzl", "any_dep_group_transition")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":python.bzl", _PYTHON_MEMBER = "MEMBER")

visibility(["//python/private"])

PYTHON_SOURCE_SPECS = [("python", "py"), ("python_stub", "pyi")]

_PYTHON_MEMBERS = [_PYTHON_MEMBER, _TEXT_MEMBER]

_python_format_aspect = dx_check_aspect("format", _PYTHON_MEMBERS, PYTHON_SOURCE_SPECS)
_python_lint_aspect = dx_check_aspect("lint", _PYTHON_MEMBERS, PYTHON_SOURCE_SPECS)
_python_typecheck_aspect = dx_check_aspect("typecheck", _PYTHON_MEMBERS, PYTHON_SOURCE_SPECS)

_python_format_check = dx_check_rule("format", _python_format_aspect, any_dep_group_transition)
_python_lint_check = dx_check_rule("lint", _python_lint_aspect, any_dep_group_transition)
_python_typecheck_check = dx_check_rule("typecheck", _python_typecheck_aspect, any_dep_group_transition)

PYTHON_CHECKS = {
    "format": _python_format_check,
    "lint": _python_lint_check,
    "typecheck": _python_typecheck_check,
}
