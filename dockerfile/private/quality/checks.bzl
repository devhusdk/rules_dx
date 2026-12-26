"""The check rules of dockerfile_library."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/web.bzl", "PRETTIER_MEMBER")
load("//dockerfile/private:library.bzl", "DOCKERFILE")
load(":dockerfile.bzl", _DOCKERFILE_MEMBER = "MEMBER")

visibility(["//dockerfile/private"])

_DOCKERFILE_SPECS = [(DOCKERFILE,)]

_DOCKERFILE_MEMBERS = [_DOCKERFILE_MEMBER, PRETTIER_MEMBER, _TEXT_MEMBER]

_dockerfile_format_aspect = dx_check_aspect("format", _DOCKERFILE_MEMBERS, _DOCKERFILE_SPECS)
_dockerfile_lint_aspect = dx_check_aspect("lint", _DOCKERFILE_MEMBERS, _DOCKERFILE_SPECS)
_dockerfile_typecheck_aspect = dx_check_aspect("typecheck", _DOCKERFILE_MEMBERS, _DOCKERFILE_SPECS)

_dockerfile_format_check = dx_check_rule("format", _dockerfile_format_aspect)
_dockerfile_lint_check = dx_check_rule("lint", _dockerfile_lint_aspect)
_dockerfile_typecheck_check = dx_check_rule("typecheck", _dockerfile_typecheck_aspect)

DOCKERFILE_CHECKS = {
    "format": _dockerfile_format_check,
    "lint": _dockerfile_lint_check,
    "typecheck": _dockerfile_typecheck_check,
}
