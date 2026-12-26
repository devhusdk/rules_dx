"""Go module file real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "modfmt": {
        "fallback": "a modfmt binary",
        "kind": "setting",
        "resources": "light",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "go_module",
)

MEMBER = real_member(_CFG)

MODFMT_MEMBER = real_member(_CFG, ["real_go_module_format"])

real_go_module_format_aspect = real_make_aspect(_CFG, "real_go_module_format")
