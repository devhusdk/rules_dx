"""The check rules of the elixir_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//erlang/private/quality:beam.bzl", _BEAM_MEMBER = "MEMBER")

visibility(["//elixir/private"])

ELIXIR_SOURCE_SPECS = [("elixir", ["ex", "exs"]), ("erlang", ["erl", "hrl"])]

_ELIXIR_MEMBERS = [_BEAM_MEMBER, _TEXT_MEMBER]

_elixir_format_aspect = dx_check_aspect("format", _ELIXIR_MEMBERS, ELIXIR_SOURCE_SPECS)
_elixir_lint_aspect = dx_check_aspect("lint", _ELIXIR_MEMBERS, ELIXIR_SOURCE_SPECS)
_elixir_typecheck_aspect = dx_check_aspect("typecheck", _ELIXIR_MEMBERS, ELIXIR_SOURCE_SPECS)

_elixir_format_check = dx_check_rule("format", _elixir_format_aspect)
_elixir_lint_check = dx_check_rule("lint", _elixir_lint_aspect)
_elixir_typecheck_check = dx_check_rule("typecheck", _elixir_typecheck_aspect)

ELIXIR_CHECKS = {
    "format": _elixir_format_check,
    "lint": _elixir_lint_check,
    "typecheck": _elixir_typecheck_check,
}
