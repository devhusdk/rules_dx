"""The check rules of the php_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/web.bzl", "PRETTIER_MEMBER")
load(":php.bzl", _PHP_MEMBER = "MEMBER")

visibility(["//php/private"])

PHP_SOURCE_SPECS = [("php", ["php"])]

PHP_PROGRAM_SPECS = PHP_SOURCE_SPECS + [("php", "")]

_PHP_MEMBERS = [PRETTIER_MEMBER, _PHP_MEMBER, _TEXT_MEMBER]

_php_format_aspect = dx_check_aspect("format", _PHP_MEMBERS, PHP_PROGRAM_SPECS)
_php_lint_aspect = dx_check_aspect("lint", _PHP_MEMBERS, PHP_PROGRAM_SPECS)
_php_typecheck_aspect = dx_check_aspect("typecheck", _PHP_MEMBERS, PHP_PROGRAM_SPECS)

_php_format_check = dx_check_rule("format", _php_format_aspect)
_php_lint_check = dx_check_rule("lint", _php_lint_aspect)
_php_typecheck_check = dx_check_rule("typecheck", _php_typecheck_aspect)

PHP_CHECKS = {
    "format": _php_format_check,
    "lint": _php_lint_check,
    "typecheck": _php_typecheck_check,
}
