"""The check rules of the public Go macros."""

load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":go.bzl", _GO_MEMBER = "MEMBER")

visibility(["//core/quality", "//go/private"])

GO_MEMBERS = [_GO_MEMBER, _TEXT_MEMBER]
GO_AND_C_MEMBERS = GO_MEMBERS + [_CC_MEMBER]

_go_format_aspect = dx_check_aspect("format", GO_MEMBERS)
_go_lint_aspect = dx_check_aspect("lint", GO_MEMBERS)
_go_typecheck_aspect = dx_check_aspect("typecheck", GO_MEMBERS)

_go_format_check = dx_check_rule("format", _go_format_aspect)
_go_lint_check = dx_check_rule("lint", _go_lint_aspect)
_go_typecheck_check = dx_check_rule("typecheck", _go_typecheck_aspect)

_go_and_c_format_aspect = dx_check_aspect("format", GO_AND_C_MEMBERS)
_go_and_c_lint_aspect = dx_check_aspect("lint", GO_AND_C_MEMBERS)
_go_and_c_typecheck_aspect = dx_check_aspect("typecheck", GO_AND_C_MEMBERS)

_go_and_c_format_check = dx_check_rule("format", _go_and_c_format_aspect)
_go_and_c_lint_check = dx_check_rule("lint", _go_and_c_lint_aspect)
_go_and_c_typecheck_check = dx_check_rule("typecheck", _go_and_c_typecheck_aspect)

_GO_CHECKS = {
    "format": _go_format_check,
    "lint": _go_lint_check,
    "typecheck": _go_typecheck_check,
}

_GO_AND_C_CHECKS = {
    "format": _go_and_c_format_check,
    "lint": _go_and_c_lint_check,
    "typecheck": _go_and_c_typecheck_check,
}

def go_checks(srcs):
    """Returns the check rule of each kind for a target with these srcs, with the C and C++ tools unless every source is a .go file."""
    only_go = not srcs or type(srcs) == "list" and all([type(src) == "string" and src.endswith(".go") for src in srcs])
    return _GO_CHECKS if only_go else _GO_AND_C_CHECKS
