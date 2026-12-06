"""CUE real quality aspects."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "cue": {
        "attr": attr.label(default = "//config:tool_cue", allow_single_file = True, cfg = "exec"),
        "env": [["CUE_REGISTRY", "none"]],
        "engine": "split",
        "kind": "file",
        "reads_sources": True,
        "resources": "light",
        "shard": "cue",
        "split_typecheck": True,
    },
}

SHARD_SPECS = {
    "real_cue_format": {
        "capability": "format",
        "doc": "Additive CUE format family aspect (cue fmt).",
        "shard": "cue",
    },
    "real_cue_typecheck": {
        "capability": "typecheck",
        "doc": "Additive CUE typecheck family aspect (cue vet -c=false).",
        "shard": "cue",
    },
}

HOOK_ORDER = ["cue"]

HOOKS = {
    "cue": default_files_hook(["cue"]),
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_cue_format_aspect = real_make_aspect(_CFG, "real_cue_format")

real_cue_typecheck_aspect = real_make_aspect(_CFG, "real_cue_typecheck")
