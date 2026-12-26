"""The check rules of the erlang_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":beam.bzl", _BEAM_MEMBER = "MEMBER")

visibility(["//erlang/private"])

ERLANG_SOURCE_SPECS = [("erlang", ["erl", "hrl"])]

_ERLANG_MEMBERS = [_BEAM_MEMBER, _TEXT_MEMBER]

_erlang_format_aspect = dx_check_aspect("format", _ERLANG_MEMBERS, ERLANG_SOURCE_SPECS)
_erlang_lint_aspect = dx_check_aspect("lint", _ERLANG_MEMBERS, ERLANG_SOURCE_SPECS)
_erlang_typecheck_aspect = dx_check_aspect("typecheck", _ERLANG_MEMBERS, ERLANG_SOURCE_SPECS)

_erlang_format_check = dx_check_rule("format", _erlang_format_aspect)
_erlang_lint_check = dx_check_rule("lint", _erlang_lint_aspect)
_erlang_typecheck_check = dx_check_rule("typecheck", _erlang_typecheck_aspect)

ERLANG_CHECKS = {
    "format": _erlang_format_check,
    "lint": _erlang_lint_check,
    "typecheck": _erlang_typecheck_check,
}
