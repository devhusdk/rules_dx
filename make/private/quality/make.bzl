"""Makefile real quality aspects (checkmake and mbake)."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "checkmake": {
        "kind": "file",
        "resources": "tiny",
    },
    "mbake": {
        "kind": "executable",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_make_lint": {
        "capability": "lint",
        "doc": "Additive Makefile lint family aspect (checkmake).",
    },
    "real_make_format": {
        "capability": "format",
        "doc": "Additive Makefile format family aspect (mbake).",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "make",
)

MEMBER = real_member(_CFG)

real_make_lint_aspect = real_make_aspect(_CFG, "real_make_lint")

real_make_format_aspect = real_make_aspect(_CFG, "real_make_format")
