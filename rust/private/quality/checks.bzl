"""The check rules of the public Rust macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:sources.bzl", "RUST")
load(":rust.bzl", _RUST_MEMBER = "MEMBER")

visibility(["//qt/private", "//rust/private"])

RUST_SOURCE_SPECS = [(RUST, "rs")]

_MEMBERS = [_RUST_MEMBER, _TEXT_MEMBER]

_rust_format_aspect = dx_check_aspect("format", _MEMBERS, RUST_SOURCE_SPECS)
_rust_lint_aspect = dx_check_aspect("lint", _MEMBERS, RUST_SOURCE_SPECS)
_rust_typecheck_aspect = dx_check_aspect("typecheck", _MEMBERS, RUST_SOURCE_SPECS)

RUST_CHECK_ASPECTS = [_rust_format_aspect, _rust_lint_aspect, _rust_typecheck_aspect]

_rust_format_check = dx_check_rule("format", _rust_format_aspect)
_rust_lint_check = dx_check_rule("lint", _rust_lint_aspect)
_rust_typecheck_check = dx_check_rule("typecheck", _rust_typecheck_aspect)

RUST_CHECKS = {
    "format": _rust_format_check,
    "lint": _rust_lint_check,
    "typecheck": _rust_typecheck_check,
}
