"""The check rules of cloudformation_library."""

load("//cloudformation/private:library.bzl", "CLOUDFORMATION")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/web.bzl", "PRETTIER_MEMBER")
load(":cloudformation.bzl", _CLOUDFORMATION_MEMBER = "MEMBER")

visibility(["//cloudformation/private"])

_CLOUDFORMATION_SPECS = [(CLOUDFORMATION,)]

_CLOUDFORMATION_MEMBERS = [_CLOUDFORMATION_MEMBER, PRETTIER_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER]

_cloudformation_format_aspect = dx_check_aspect("format", _CLOUDFORMATION_MEMBERS, _CLOUDFORMATION_SPECS)
_cloudformation_lint_aspect = dx_check_aspect("lint", _CLOUDFORMATION_MEMBERS, _CLOUDFORMATION_SPECS)
_cloudformation_typecheck_aspect = dx_check_aspect("typecheck", _CLOUDFORMATION_MEMBERS, _CLOUDFORMATION_SPECS)

_cloudformation_format_check = dx_check_rule("format", _cloudformation_format_aspect)
_cloudformation_lint_check = dx_check_rule("lint", _cloudformation_lint_aspect)
_cloudformation_typecheck_check = dx_check_rule("typecheck", _cloudformation_typecheck_aspect)

CLOUDFORMATION_CHECKS = {
    "format": _cloudformation_format_check,
    "lint": _cloudformation_lint_check,
    "typecheck": _cloudformation_typecheck_check,
}
