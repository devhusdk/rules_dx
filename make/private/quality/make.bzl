"""Makefile real quality aspects (checkmake and mbake)."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

TOOLS = {
    "checkmake": {
        "attr": attr.label(default = "//config:tool_checkmake", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_checkmake"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "make",
    },
    "mbake": {
        "attr": attr.label(default = "//config:tool_mbake", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_mbake"),
        "engine": "split",
        "kind": "executable",
        "resources": "light",
        "shard": "make",
    },
}

SHARD_SPECS = {
    "real_make_lint": {
        "capability": "lint",
        "doc": "Additive Makefile lint family aspect (checkmake).",
        "shard": "make",
    },
    "real_make_format": {
        "capability": "format",
        "doc": "Additive Makefile format family aspect (mbake).",
        "shard": "make",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_make_lint_aspect = real_make_aspect(_CFG, "real_make_lint")

real_make_format_aspect = real_make_aspect(_CFG, "real_make_format")
