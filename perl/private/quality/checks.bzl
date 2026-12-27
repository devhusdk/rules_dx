"""The check rules of the perl_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//perl/private:source_specs.bzl", "PERL_PROGRAM_SPECS")
load(":perl.bzl", _PERL_MEMBER = "MEMBER")

visibility(["//perl/private"])

_PERL_MEMBERS = [_PERL_MEMBER, _TEXT_MEMBER]

_perl_format_aspect = dx_check_aspect("format", _PERL_MEMBERS, PERL_PROGRAM_SPECS)
_perl_lint_aspect = dx_check_aspect("lint", _PERL_MEMBERS, PERL_PROGRAM_SPECS)
_perl_typecheck_aspect = dx_check_aspect("typecheck", _PERL_MEMBERS, PERL_PROGRAM_SPECS)

_perl_format_check = dx_check_rule("format", _perl_format_aspect)
_perl_lint_check = dx_check_rule("lint", _perl_lint_aspect)
_perl_typecheck_check = dx_check_rule("typecheck", _perl_typecheck_aspect)

PERL_CHECKS = {
    "format": _perl_format_check,
    "lint": _perl_lint_check,
    "typecheck": _perl_typecheck_check,
}
