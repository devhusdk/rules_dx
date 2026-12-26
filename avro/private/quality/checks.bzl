"""The check rules of avro_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//javascript/private/quality:prettier_redocly.bzl", _PRETTIER_REDOCLY_MEMBER = "MEMBER")
load(":avro.bzl", _AVRO_MEMBER = "MEMBER")

visibility(["//avro/private"])

_AVRO_MEMBERS = [_AVRO_MEMBER, _PRETTIER_REDOCLY_MEMBER, _TEXT_MEMBER]

_avro_format_aspect = dx_check_aspect("format", _AVRO_MEMBERS)
_avro_lint_aspect = dx_check_aspect("lint", _AVRO_MEMBERS)
_avro_typecheck_aspect = dx_check_aspect("typecheck", _AVRO_MEMBERS)

_avro_format_check = dx_check_rule("format", _avro_format_aspect)
_avro_lint_check = dx_check_rule("lint", _avro_lint_aspect)
_avro_typecheck_check = dx_check_rule("typecheck", _avro_typecheck_aspect)

AVRO_CHECKS = {
    "format": _avro_format_check,
    "lint": _avro_lint_check,
    "typecheck": _avro_typecheck_check,
}
