"""Typst real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "tinymist": {
        "kind": "file",
        "resources": "light",
    },
    "typstyle": {
        "kind": "file",
        "resources": "light",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "typst",
)

MEMBER = real_member(_CFG)

real_typst_format_aspect = real_make_aspect(_CFG, "real_typst_format")

real_typst_lint_aspect = real_make_aspect(_CFG, "real_typst_lint")
