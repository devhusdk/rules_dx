"""The check rules of the ocaml_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":ocaml.bzl", _OCAML_MEMBER = "MEMBER")

visibility(["//ocaml/private"])

OCAML_SOURCE_SPECS = [("ocaml", ["ml", "mli"])]

_OCAML_MEMBERS = [_OCAML_MEMBER, _TEXT_MEMBER]

_ocaml_format_aspect = dx_check_aspect("format", _OCAML_MEMBERS, OCAML_SOURCE_SPECS)
_ocaml_lint_aspect = dx_check_aspect("lint", _OCAML_MEMBERS, OCAML_SOURCE_SPECS)
_ocaml_typecheck_aspect = dx_check_aspect("typecheck", _OCAML_MEMBERS, OCAML_SOURCE_SPECS)

_ocaml_format_check = dx_check_rule("format", _ocaml_format_aspect)
_ocaml_lint_check = dx_check_rule("lint", _ocaml_lint_aspect)
_ocaml_typecheck_check = dx_check_rule("typecheck", _ocaml_typecheck_aspect)

OCAML_CHECKS = {
    "format": _ocaml_format_check,
    "lint": _ocaml_lint_check,
    "typecheck": _ocaml_typecheck_check,
}
