"""The check rules of the public Protocol Buffers macro."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/protobuf.bzl", _PROTOBUF_MEMBER = "MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")

visibility(["//core/quality", "//protobuf/private"])

PROTOBUF_MEMBERS = [_PROTOBUF_MEMBER, _TEXT_MEMBER]

_protobuf_format_aspect = dx_check_aspect("format", PROTOBUF_MEMBERS)
_protobuf_lint_aspect = dx_check_aspect("lint", PROTOBUF_MEMBERS)
_protobuf_typecheck_aspect = dx_check_aspect("typecheck", PROTOBUF_MEMBERS)

_protobuf_format_check = dx_check_rule("format", _protobuf_format_aspect)
_protobuf_lint_check = dx_check_rule("lint", _protobuf_lint_aspect)
_protobuf_typecheck_check = dx_check_rule("typecheck", _protobuf_typecheck_aspect)

PROTOBUF_CHECKS = {
    "format": _protobuf_format_check,
    "lint": _protobuf_lint_check,
    "typecheck": _protobuf_typecheck_check,
}
