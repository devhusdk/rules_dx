"""The check rules of terraform_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":terraform.bzl", _TERRAFORM_MEMBER = "MEMBER")

visibility(["//core/quality", "//terraform/private"])

TERRAFORM_MEMBERS = [_TERRAFORM_MEMBER, _TEXT_MEMBER]

_terraform_format_aspect = dx_check_aspect("format", TERRAFORM_MEMBERS)
_terraform_lint_aspect = dx_check_aspect("lint", TERRAFORM_MEMBERS)
_terraform_typecheck_aspect = dx_check_aspect("typecheck", TERRAFORM_MEMBERS)

_terraform_format_check = dx_check_rule("format", _terraform_format_aspect)
_terraform_lint_check = dx_check_rule("lint", _terraform_lint_aspect)
_terraform_typecheck_check = dx_check_rule("typecheck", _terraform_typecheck_aspect)

TERRAFORM_CHECKS = {
    "format": _terraform_format_check,
    "lint": _terraform_lint_check,
    "typecheck": _terraform_typecheck_check,
}
