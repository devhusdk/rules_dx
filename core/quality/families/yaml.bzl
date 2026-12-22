"""Yaml real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "yamlfmt": {
        "kind": "file",
        "resources": "tiny",
    },
    "yamllint": {
        "kind": "executable",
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
    shard = "yaml",
)

MEMBER = real_member(_CFG)

real_yaml_format_aspect = real_make_aspect(_CFG, "real_yaml_format")

real_yaml_lint_aspect = real_make_aspect(_CFG, "real_yaml_lint")
