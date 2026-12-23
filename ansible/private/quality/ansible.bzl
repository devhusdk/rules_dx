"""Ansible real quality aspects (ansible-lint, yamlfmt)."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")

visibility(["//core/quality", "//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "ansible_lint": {
        "kind": "executable",
        "resources": "medium",
    },
    "yamlfmt": {
        "kind": "file",
        "resources": "tiny",
    },
}

def _yamlfmt_hook(_target, _ctx, resolved, _capability, _what, shared):
    ansible = {f.short_path: True for f in shared.direct_files.get("ansible", [])}
    kept = []
    for stage in resolved:
        if stage["tool"] != "yamlfmt":
            kept.append(stage)
            continue
        sources = [path for path in stage["sources"] if path in ansible]
        if len(sources) > 0:
            narrowed = dict(stage)
            narrowed["sources"] = sources
            kept.append(narrowed)
    return real_context(resolved = kept, options = {"args": ["document_start"]})

HOOK_ORDER = ["yamlfmt"]

HOOKS = {"yamlfmt": _yamlfmt_hook}

_CFG = real_config(
    tools = TOOLS,
    shard = "ansible",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_ansible_format_aspect = real_make_aspect(_CFG, "real_ansible_format")

real_ansible_lint_aspect = real_make_aspect(_CFG, "real_ansible_lint")
