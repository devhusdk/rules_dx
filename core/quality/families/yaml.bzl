"""Yaml real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "yamlfmt": {
        "attr": attr.label(default = "//config:tool_yamlfmt", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_yamlfmt"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "yaml",
    },
    "yamllint": {
        "attr": attr.label(default = "//config:tool_yamllint", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_yamllint"),
        "engine": "split",
        "kind": "executable",
        "resources": "medium",
        "shard": "yaml",
    },
}

SHARD_SPECS = {
    "real_yaml_format": {
        "capability": "format",
        "doc": "Additive YAML format family aspect (yamlfmt).",
        "shard": "yaml",
    },
    "real_yaml_lint": {
        "capability": "lint",
        "doc": "Additive YAML lint family aspect (yamllint).",
        "shard": "yaml",
    },
}

def _yamlfmt_hook(_target, _ctx, resolved, _capability, _what, shared):
    ansible = {f.short_path: True for f in shared.direct_files.get("ansible", [])}
    kept = []
    for stage in resolved:
        if stage["tool"] != "yamlfmt":
            kept.append(stage)
            continue
        sources = [path for path in stage["sources"] if path not in ansible]
        if len(sources) > 0:
            narrowed = dict(stage)
            narrowed["sources"] = sources
            kept.append(narrowed)
    return real_context(resolved = kept, options = {"args": ["document_start"]})

HOOK_ORDER = ["yamlfmt"]

HOOKS = {"yamlfmt": _yamlfmt_hook}

_CFG = real_config(
    context_hooks = HOOKS,
    hook_order = HOOK_ORDER,
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_yaml_format_aspect = real_make_aspect(_CFG, "real_yaml_format")

real_yaml_lint_aspect = real_make_aspect(_CFG, "real_yaml_lint")
