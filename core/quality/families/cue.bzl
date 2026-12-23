"""CUE real quality aspects."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "cue": {
        "env": [["CUE_REGISTRY", "none"]],
        "kind": "file",
        "resources": "light",
    },
}

HOOK_ORDER = ["cue"]

HOOKS = {
    "cue": default_files_hook(["cue"]),
}

_CFG = real_config(
    tools = TOOLS,
    shard = "cue",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_cue_format_aspect = real_make_aspect(_CFG, "real_cue_format")

real_cue_typecheck_aspect = real_make_aspect(_CFG, "real_cue_typecheck")
