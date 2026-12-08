"""Nix real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "deadnix": {
        "attr": attr.label(default = "//config:tool_deadnix", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_deadnix"),
        "engine": "split",
        "kind": "executable",
        "resources": "light",
        "shard": "nix",
    },
    "nixfmt": {
        "attr": attr.label(default = "//config:tool_nixfmt", allow_files = True, cfg = "exec"),
        "engine": "split",
        "fallback": "=<label of a nixfmt executable>",
        "kind": "file",
        "resources": "light",
        "shard": "nix",
    },
}

SHARD_SPECS = {
    "real_nix_format": {
        "capability": "format",
        "doc": "Additive Nix format family aspect (nixfmt).",
        "shard": "nix",
    },
    "real_nix_lint": {
        "capability": "lint",
        "doc": "Additive Nix lint family aspect (deadnix).",
        "shard": "nix",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_nix_format_aspect = real_make_aspect(_CFG, "real_nix_format")

real_nix_lint_aspect = real_make_aspect(_CFG, "real_nix_lint")
