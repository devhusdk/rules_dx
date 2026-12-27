"""The check rules of asciidoc_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "ASCIIDOCTOR_MEMBER", "LYCHEE_MEMBER", "VALE_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":library.bzl", "ASCIIDOC")

visibility("private")

_ASCIIDOC_SPECS = [(ASCIIDOC,)]

_ASCIIDOC_MEMBERS = [ASCIIDOCTOR_MEMBER, LYCHEE_MEMBER, _TEXT_MEMBER, VALE_MEMBER]

_asciidoc_format_aspect = dx_check_aspect("format", _ASCIIDOC_MEMBERS, _ASCIIDOC_SPECS)
_asciidoc_lint_aspect = dx_check_aspect("lint", _ASCIIDOC_MEMBERS, _ASCIIDOC_SPECS)
_asciidoc_typecheck_aspect = dx_check_aspect("typecheck", _ASCIIDOC_MEMBERS, _ASCIIDOC_SPECS)

_asciidoc_format_check = dx_check_rule("format", _asciidoc_format_aspect)
_asciidoc_lint_check = dx_check_rule("lint", _asciidoc_lint_aspect)
_asciidoc_typecheck_check = dx_check_rule("typecheck", _asciidoc_typecheck_aspect)

ASCIIDOC_CHECKS = {
    "format": _asciidoc_format_check,
    "lint": _asciidoc_lint_check,
    "typecheck": _asciidoc_typecheck_check,
}
