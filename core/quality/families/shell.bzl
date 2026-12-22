"""Shell real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "shellcheck": {
        "config": real_config_flag("//config:config_shellcheck"),
        "kind": "file",
        "resources": "tiny",
    },
    "shfmt": {
        "config": real_config_flag("//config:config_shfmt"),
        "kind": "file",
        "resources": "tiny",
    },
}

SHARD_SPECS = {
    "real_shell_lint": {
        "capability": "lint",
        "doc": "Additive shell lint family aspect (ShellCheck).",
    },
    "real_shell_format": {
        "capability": "format",
        "doc": "Additive shell format family aspect (shfmt).",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "shell",
)

MEMBER = real_member(_CFG)

real_shell_format_aspect = real_make_aspect(_CFG, "real_shell_format")

real_shell_lint_aspect = real_make_aspect(_CFG, "real_shell_lint")
