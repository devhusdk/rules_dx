"""The check rules of kubernetes_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/yaml.bzl", "YAMLFMT_MEMBER")
load(":kubernetes.bzl", "MANIFEST_MEMBER")

visibility(["//core/quality", "//kubernetes/private"])

KUBERNETES_MEMBERS = [MANIFEST_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER, YAMLFMT_MEMBER]

_kubernetes_format_aspect = dx_check_aspect("format", KUBERNETES_MEMBERS)
_kubernetes_lint_aspect = dx_check_aspect("lint", KUBERNETES_MEMBERS)
_kubernetes_typecheck_aspect = dx_check_aspect("typecheck", KUBERNETES_MEMBERS)

_kubernetes_format_check = dx_check_rule("format", _kubernetes_format_aspect)
_kubernetes_lint_check = dx_check_rule("lint", _kubernetes_lint_aspect)
_kubernetes_typecheck_check = dx_check_rule("typecheck", _kubernetes_typecheck_aspect)

KUBERNETES_CHECKS = {
    "format": _kubernetes_format_check,
    "lint": _kubernetes_lint_check,
    "typecheck": _kubernetes_typecheck_check,
}
