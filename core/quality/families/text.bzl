"""Text real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "ast_grep": {
        "config": real_config_flag("//config:config_ast_grep"),
        "engine": "split",
        "kind": "file",
        "resources": "tiny",
        "shard": "text",
    },
    "keep_sorted": {
        "engine": "split",
        "kind": "file",
        "resources": "tiny",
        "shard": "text",
    },
    "typos": {
        "config": real_config_flag("//config:config_typos"),
        "engine": "split",
        "kind": "file",
        "resources": "tiny",
        "shard": "text",
    },
}

SHARD_SPECS = {
    "real_text_lint": {
        "capability": "lint",
        "doc": "Additive text lint family aspect (ast-grep, keep-sorted, typos).",
        "shard": "text",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_text_lint_aspect = real_make_aspect(_CFG, "real_text_lint")
