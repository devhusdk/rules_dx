"""Prettier and Redocly quality tools; loads no JavaScript rules, so any language can use them."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:real_core.bzl", "real_config", "real_member")

visibility(["//api_spec/private", "//avro/private/quality", "//cloudformation/private/quality", "//core/quality", "//dockerfile/private/quality", "//helm/private", "//javascript/private/quality", "//php/private/quality"])

TOOLS = {
    "prettier": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "light",
        "shard": "prettier",
    },
    "redocly": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "light",
        "shard": "redocly",
    },
}

SHARD_SPECS = {
    "real_js_prettier_format": {
        "capability": "format",
        "shard": "prettier",
    },
    "real_js_redocly_lint": {
        "capability": "lint",
        "shard": "redocly",
    },
}

HOOK_ORDER = ["redocly"]

HOOKS = {"redocly": default_files_hook(["yaml", "yml", "json"])}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

PRETTIER_MEMBER = real_member(_CFG, ["real_js_prettier_format"])
