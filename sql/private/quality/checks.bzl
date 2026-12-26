"""The check rules of sql_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":sql.bzl", _SQL_MEMBER = "MEMBER")

visibility(["//sql/private"])

SQL_SOURCE_SPECS = [("sql", ["sql"])]

_SQL_MEMBERS = [_SQL_MEMBER, _TEXT_MEMBER]

_sql_format_aspect = dx_check_aspect("format", _SQL_MEMBERS, SQL_SOURCE_SPECS)
_sql_lint_aspect = dx_check_aspect("lint", _SQL_MEMBERS, SQL_SOURCE_SPECS)
_sql_typecheck_aspect = dx_check_aspect("typecheck", _SQL_MEMBERS, SQL_SOURCE_SPECS)

_sql_format_check = dx_check_rule("format", _sql_format_aspect)
_sql_lint_check = dx_check_rule("lint", _sql_lint_aspect)
_sql_typecheck_check = dx_check_rule("typecheck", _sql_typecheck_aspect)

SQL_CHECKS = {
    "format": _sql_format_check,
    "lint": _sql_lint_check,
    "typecheck": _sql_typecheck_check,
}
