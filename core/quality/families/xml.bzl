"""Xml real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "xml_check": {
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "xml",
    },
}

SHARD_SPECS = {
    "real_xml_lint": {
        "capability": "lint",
        "doc": "Additive XML lint family aspect (xml_check).",
        "shard": "xml",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_xml_lint_aspect = real_make_aspect(_CFG, "real_xml_lint")
