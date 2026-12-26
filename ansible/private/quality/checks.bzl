"""The check rules of ansible_library."""

load("//ansible/private:layout.bzl", "ANSIBLE", "YAML")
load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/core.bzl", "SCHEMA_CHECK_MEMBER")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//core/quality:families/yaml.bzl", _YAML_MEMBER = "MEMBER")
load(":ansible.bzl", _ANSIBLE_MEMBER = "MEMBER")

visibility(["//ansible/private"])

_ANSIBLE_SPECS = [(ANSIBLE,), (YAML,)]

_ANSIBLE_MEMBERS = [_ANSIBLE_MEMBER, SCHEMA_CHECK_MEMBER, _TEXT_MEMBER, _YAML_MEMBER]

_ansible_format_aspect = dx_check_aspect("format", _ANSIBLE_MEMBERS, _ANSIBLE_SPECS)
_ansible_lint_aspect = dx_check_aspect("lint", _ANSIBLE_MEMBERS, _ANSIBLE_SPECS)
_ansible_typecheck_aspect = dx_check_aspect("typecheck", _ANSIBLE_MEMBERS, _ANSIBLE_SPECS)

_ansible_format_check = dx_check_rule("format", _ansible_format_aspect)
_ansible_lint_check = dx_check_rule("lint", _ansible_lint_aspect)
_ansible_typecheck_check = dx_check_rule("typecheck", _ansible_typecheck_aspect)

ANSIBLE_CHECKS = {
    "format": _ansible_format_check,
    "lint": _ansible_lint_check,
    "typecheck": _ansible_typecheck_check,
}
