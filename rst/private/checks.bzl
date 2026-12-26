"""The check rules of rst_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "DOCSTRFMT_MEMBER", "LYCHEE_MEMBER", "VALE_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":library.bzl", "RST")

visibility("private")

_RST_SPECS = [(RST,)]

_RST_MEMBERS = [DOCSTRFMT_MEMBER, LYCHEE_MEMBER, _TEXT_MEMBER, VALE_MEMBER]

_rst_format_aspect = dx_check_aspect("format", _RST_MEMBERS, _RST_SPECS)
_rst_lint_aspect = dx_check_aspect("lint", _RST_MEMBERS, _RST_SPECS)
_rst_typecheck_aspect = dx_check_aspect("typecheck", _RST_MEMBERS, _RST_SPECS)

_rst_format_check = dx_check_rule("format", _rst_format_aspect)
_rst_lint_check = dx_check_rule("lint", _rst_lint_aspect)
_rst_typecheck_check = dx_check_rule("typecheck", _rst_typecheck_aspect)

RST_CHECKS = {
    "format": _rst_format_check,
    "lint": _rst_lint_check,
    "typecheck": _rst_typecheck_check,
}
