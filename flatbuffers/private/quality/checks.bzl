"""The check rules of flatbuffers_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":flatbuffers.bzl", _FLATBUFFERS_MEMBER = "MEMBER")

visibility(["//flatbuffers/private"])

FLATBUFFERS_SOURCE_SPECS = [("flatbuffers", ["fbs"])]

_FLATBUFFERS_MEMBERS = [_FLATBUFFERS_MEMBER, _TEXT_MEMBER]

_flatbuffers_format_aspect = dx_check_aspect("format", _FLATBUFFERS_MEMBERS, FLATBUFFERS_SOURCE_SPECS)
_flatbuffers_lint_aspect = dx_check_aspect("lint", _FLATBUFFERS_MEMBERS, FLATBUFFERS_SOURCE_SPECS)
_flatbuffers_typecheck_aspect = dx_check_aspect("typecheck", _FLATBUFFERS_MEMBERS, FLATBUFFERS_SOURCE_SPECS)

_flatbuffers_format_check = dx_check_rule("format", _flatbuffers_format_aspect)
_flatbuffers_lint_check = dx_check_rule("lint", _flatbuffers_lint_aspect)
_flatbuffers_typecheck_check = dx_check_rule("typecheck", _flatbuffers_typecheck_aspect)

FLATBUFFERS_CHECKS = {
    "format": _flatbuffers_format_check,
    "lint": _flatbuffers_lint_check,
    "typecheck": _flatbuffers_typecheck_check,
}
