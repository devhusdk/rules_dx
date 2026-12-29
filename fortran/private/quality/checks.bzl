"""The check rules of the fortran_* rules."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":fortran.bzl", _FORTRAN_MEMBER = "MEMBER")

visibility(["//fortran/private", "//fortran/tests/fixtures/runtime"])

FORTRAN_EXTENSIONS = ["f", "for", "f90", "f95", "f03", "f08", "F", "FOR", "fpp", "FPP", "F90", "F95", "F03", "F08"]

FORTRAN_SOURCE_SPECS = [("fortran", FORTRAN_EXTENSIONS + ["inc"])]

_FORTRAN_MEMBERS = [_FORTRAN_MEMBER, _TEXT_MEMBER]

_fortran_format_aspect = dx_check_aspect("format", _FORTRAN_MEMBERS, FORTRAN_SOURCE_SPECS)
_fortran_lint_aspect = dx_check_aspect("lint", _FORTRAN_MEMBERS, FORTRAN_SOURCE_SPECS)
_fortran_typecheck_aspect = dx_check_aspect("typecheck", _FORTRAN_MEMBERS, FORTRAN_SOURCE_SPECS)

_fortran_format_check = dx_check_rule("format", _fortran_format_aspect)
_fortran_lint_check = dx_check_rule("lint", _fortran_lint_aspect)
_fortran_typecheck_check = dx_check_rule("typecheck", _fortran_typecheck_aspect)

FORTRAN_CHECKS = {
    "format": _fortran_format_check,
    "lint": _fortran_lint_check,
    "typecheck": _fortran_typecheck_check,
}
