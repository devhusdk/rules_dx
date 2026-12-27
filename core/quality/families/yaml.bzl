"""Yaml real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "yamlfmt": {
        "classes": ["github_workflow", "kubernetes", "yaml"],
        "kind": "file",
        "resources": "tiny",
    },
    "yamllint": {
        "kind": "executable",
        "resources": "tiny",
    },
}

def _yamlfmt_hook(_target, _ctx, resolved, _capability, _what, _shared):
    """Keeps JSON files from yamlfmt, which writes them back as YAML that JSON parsers reject."""
    kept = []
    json_files = []
    for stage in resolved:
        if stage["tool"] == "yamlfmt":
            json_files = [path for path in stage["sources"] if path.endswith(".json")]
            stage = dict(stage, sources = [path for path in stage["sources"] if path not in json_files])
        if stage["sources"]:
            kept.append(stage)
    return real_context(
        resolved = kept,
        options = {"args": ["document_start"]},
        notes = ["yamlfmt on " + " ".join(json_files) + ": skipped, it formats YAML only"] if json_files else [],
    )

HOOK_ORDER = ["yamlfmt"]

HOOKS = {"yamlfmt": _yamlfmt_hook}

_CFG = real_config(
    context_hooks = HOOKS,
    hook_order = HOOK_ORDER,
    tools = TOOLS,
    shard = "yaml",
)

MEMBER = real_member(_CFG)

YAMLFMT_MEMBER = real_member(_CFG, ["real_yaml_format"])

real_yaml_format_aspect = real_make_aspect(_CFG, "real_yaml_format")

real_yaml_lint_aspect = real_make_aspect(_CFG, "real_yaml_lint")
