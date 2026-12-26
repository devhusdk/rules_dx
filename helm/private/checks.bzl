"""The check rules of helm_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/web.bzl", "PRETTIER_MEMBER")
load("//kubernetes/private/quality:kubernetes.bzl", _KUBERNETES_MEMBER = "MEMBER")
load(":library.bzl", "HELM")

visibility("private")

_HELM_SPECS = [(HELM,)]

_HELM_MEMBERS = [_KUBERNETES_MEMBER, PRETTIER_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER]

_helm_format_aspect = dx_check_aspect("format", _HELM_MEMBERS, _HELM_SPECS)
_helm_lint_aspect = dx_check_aspect("lint", _HELM_MEMBERS, _HELM_SPECS)
_helm_typecheck_aspect = dx_check_aspect("typecheck", _HELM_MEMBERS, _HELM_SPECS)

_helm_format_check = dx_check_rule("format", _helm_format_aspect)
_helm_lint_check = dx_check_rule("lint", _helm_lint_aspect)
_helm_typecheck_check = dx_check_rule("typecheck", _helm_typecheck_aspect)

HELM_CHECKS = {
    "format": _helm_format_check,
    "lint": _helm_lint_check,
    "typecheck": _helm_typecheck_check,
}
