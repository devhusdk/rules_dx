"""The check rules of capnproto_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":capnproto.bzl", _CAPNPROTO_MEMBER = "MEMBER")

visibility(["//capnproto/private"])

_CAPNPROTO_MEMBERS = [_CAPNPROTO_MEMBER, _TEXT_MEMBER]

_capnproto_format_aspect = dx_check_aspect("format", _CAPNPROTO_MEMBERS)
_capnproto_lint_aspect = dx_check_aspect("lint", _CAPNPROTO_MEMBERS)
_capnproto_typecheck_aspect = dx_check_aspect("typecheck", _CAPNPROTO_MEMBERS)

_capnproto_format_check = dx_check_rule("format", _capnproto_format_aspect)
_capnproto_lint_check = dx_check_rule("lint", _capnproto_lint_aspect)
_capnproto_typecheck_check = dx_check_rule("typecheck", _capnproto_typecheck_aspect)

CAPNPROTO_CHECKS = {
    "format": _capnproto_format_check,
    "lint": _capnproto_lint_check,
    "typecheck": _capnproto_typecheck_check,
}
