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

SHARD_SPECS = {
    "real_typst_format": {
        "capability": "format",
        "doc": "Additive Typst format family aspect (typstyle).",
    },
    "real_typst_lint": {
        "capability": "lint",
        "doc": "Additive Typst lint family aspect (tinymist).",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "typst",
)

MEMBER = real_member(_CFG)

real_typst_format_aspect = real_make_aspect(_CFG, "real_typst_format")

real_typst_lint_aspect = real_make_aspect(_CFG, "real_typst_lint")
