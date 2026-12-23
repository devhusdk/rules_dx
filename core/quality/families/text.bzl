"""Text real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "ast_grep": {
        "kind": "file",
        "resources": "tiny",
    },
    "keep_sorted": {
        "kind": "file",
        "resources": "tiny",
    },
    "typos": {
        "kind": "file",
        "resources": "tiny",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "text",
    every_language = True,
)

MEMBER = real_member(_CFG)

real_text_lint_aspect = real_make_aspect(_CFG, "real_text_lint")
