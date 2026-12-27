"""The check rules of api_spec_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/web.bzl", "PRETTIER_REDOCLY_MEMBER")
load(":library.bzl", "API_SPEC", "API_SPEC_REF")

visibility(["//api_spec/private"])

_API_SPEC_SPECS = [(API_SPEC,), (API_SPEC_REF,)]

_API_SPEC_MEMBERS = [PRETTIER_REDOCLY_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER]

_api_spec_format_aspect = dx_check_aspect("format", _API_SPEC_MEMBERS, _API_SPEC_SPECS)
_api_spec_lint_aspect = dx_check_aspect("lint", _API_SPEC_MEMBERS, _API_SPEC_SPECS)
_api_spec_typecheck_aspect = dx_check_aspect("typecheck", _API_SPEC_MEMBERS, _API_SPEC_SPECS)

_api_spec_format_check = dx_check_rule("format", _api_spec_format_aspect)
_api_spec_lint_check = dx_check_rule("lint", _api_spec_lint_aspect)
_api_spec_typecheck_check = dx_check_rule("typecheck", _api_spec_typecheck_aspect)

API_SPEC_CHECKS = {
    "format": _api_spec_format_check,
    "lint": _api_spec_lint_check,
    "typecheck": _api_spec_typecheck_check,
}
