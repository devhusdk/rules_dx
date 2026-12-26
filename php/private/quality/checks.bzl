"""The check rules of the php_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//javascript/private/quality:prettier_redocly.bzl", "PRETTIER_MEMBER")
load(":php.bzl", _PHP_MEMBER = "MEMBER")

visibility(["//core/quality", "//php/private"])

PHP_MEMBERS = [PRETTIER_MEMBER, _PHP_MEMBER, _TEXT_MEMBER]

_php_format_aspect = dx_check_aspect("format", PHP_MEMBERS)
_php_lint_aspect = dx_check_aspect("lint", PHP_MEMBERS)
_php_typecheck_aspect = dx_check_aspect("typecheck", PHP_MEMBERS)

_php_format_check = dx_check_rule("format", _php_format_aspect)
_php_lint_check = dx_check_rule("lint", _php_lint_aspect)
_php_typecheck_check = dx_check_rule("typecheck", _php_typecheck_aspect)

PHP_CHECKS = {
    "format": _php_format_check,
    "lint": _php_lint_check,
    "typecheck": _php_typecheck_check,
}
