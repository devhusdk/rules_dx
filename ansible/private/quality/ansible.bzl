"""Ansible real quality aspects (ansible-lint, yamlfmt)."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

visibility(["//core/quality", "//core/quality/testdata", "//tools/testing/conformance"])

TOOLS = {
    "ansible_lint": {
        "kind": "executable",
        "resources": "medium",
    },
    "yamlfmt": {
        "classes": ["ansible"],
        "kind": "file",
        "resources": "tiny",
    },
}

def _yamlfmt_hook(_target, _ctx, _resolved, _capability, _what, _shared):
    return real_context(options = {"args": ["document_start"]})

def _ansible_lint_hook(target, _ctx, _resolved, _capability, _what, _shared):
    files = target[DefaultInfo].files
    return real_context(late_staged = [files], resolve_lists = [real_resolve_list(files)])

HOOK_ORDER = ["ansible_lint", "yamlfmt"]

HOOKS = {
    "ansible_lint": _ansible_lint_hook,
    "yamlfmt": _yamlfmt_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard = "ansible",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_ansible_format_aspect = real_make_aspect(_CFG, "real_ansible_format")

real_ansible_lint_aspect = real_make_aspect(_CFG, "real_ansible_lint")
