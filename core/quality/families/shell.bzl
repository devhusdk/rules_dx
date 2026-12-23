"""Shell real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "shellcheck": {
        "kind": "file",
        "resources": "tiny",
    },
    "shfmt": {
        "kind": "file",
        "resources": "tiny",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "shell",
)

MEMBER = real_member(_CFG)

real_shell_format_aspect = real_make_aspect(_CFG, "real_shell_format")

real_shell_lint_aspect = real_make_aspect(_CFG, "real_shell_lint")
