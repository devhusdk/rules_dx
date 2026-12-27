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

_DEP_GROUP_ATTRS = {"dep_group": attr.string(doc = "The dependency group that the packages of the target come from, or empty for the first one that has each package.")}

_python_format_check = dx_check_rule("format", _python_format_aspect, any_dep_group_transition, _DEP_GROUP_ATTRS)
_python_lint_check = dx_check_rule("lint", _python_lint_aspect, any_dep_group_transition, _DEP_GROUP_ATTRS)
_python_typecheck_check = dx_check_rule("typecheck", _python_typecheck_aspect, any_dep_group_transition, _DEP_GROUP_ATTRS)

PYTHON_CHECKS = {
    "format": _python_format_check,
    "lint": _python_lint_check,
    "typecheck": _python_typecheck_check,
}

def _in_dep_group(check, dep_group):
    return lambda **kwargs: check(dep_group = dep_group, **kwargs)

def python_library_checks(dep_group):
    """Returns the check rules of a library whose packages come from dep_group, or from any group when it is None."""
    if not dep_group:
        return PYTHON_CHECKS
    return {kind: _in_dep_group(check, dep_group) for kind, check in PYTHON_CHECKS.items()}
