"""Ansible real quality aspects (ansible-lint, yamlfmt)."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")

TOOLS = {
    "ansible_lint": {
        "attr": attr.label(default = "//config:tool_ansible_lint", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_ansible_lint"),
        "engine": "split",
        "kind": "executable",
        "resources": "heavy",
        "shard": "ansible",
    },
    "yamlfmt": {
        "attr": attr.label(default = "//config:tool_yamlfmt", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_yamlfmt"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "ansible",
    },
}

SHARD_SPECS = {
    "real_ansible_format": {
        "capability": "format",
        "doc": "Additive Ansible format family aspect (yamlfmt).",
        "shard": "ansible",
    },
    "real_ansible_lint": {
        "capability": "lint",
        "doc": "Additive Ansible lint family aspect (ansible-lint).",
        "shard": "ansible",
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
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_ansible_format_aspect = real_make_aspect(_CFG, "real_ansible_format")

real_ansible_lint_aspect = real_make_aspect(_CFG, "real_ansible_lint")
