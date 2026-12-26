"""Shell quality tools for rules that name the class of their sources."""

load("//core/quality:real_core.bzl", "real_config", "real_member")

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

MEMBER = real_member(real_config(
    tools = TOOLS,
    shard = "shell",
))
