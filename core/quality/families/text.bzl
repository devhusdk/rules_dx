"""Text real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "keep_sorted": {
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "text",
    },
    "typos": {
        "config": real_config_flag("//config:config_typos"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "text",
    },
}

SHARD_SPECS = {
    "real_text_lint": {
        "capability": "lint",
        "doc": "Additive text lint family aspect (keep-sorted, typos).",
        "shard": "text",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_text_lint_aspect = real_make_aspect(_CFG, "real_text_lint")
