"""The check rules of the public Protocol Buffers macro."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/protobuf.bzl", _PROTOBUF_MEMBER = "MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:sources.bzl", "PROTOBUF")

visibility(["//protobuf/private"])

_PROTOBUF_SPECS = [(PROTOBUF,)]

_PROTOBUF_MEMBERS = [_PROTOBUF_MEMBER, _TEXT_MEMBER]

_protobuf_format_aspect = dx_check_aspect("format", _PROTOBUF_MEMBERS, _PROTOBUF_SPECS)
_protobuf_lint_aspect = dx_check_aspect("lint", _PROTOBUF_MEMBERS, _PROTOBUF_SPECS)
_protobuf_typecheck_aspect = dx_check_aspect("typecheck", _PROTOBUF_MEMBERS, _PROTOBUF_SPECS)

_protobuf_format_check = dx_check_rule("format", _protobuf_format_aspect)
_protobuf_lint_check = dx_check_rule("lint", _protobuf_lint_aspect)
_protobuf_typecheck_check = dx_check_rule("typecheck", _protobuf_typecheck_aspect)

PROTOBUF_CHECKS = {
    "format": _protobuf_format_check,
    "lint": _protobuf_lint_check,
    "typecheck": _protobuf_typecheck_check,
}
