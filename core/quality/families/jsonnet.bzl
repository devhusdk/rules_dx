"""Jsonnet real quality aspects."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "jsonnetfmt": {
        "kind": "file",
        "resources": "light",
    },
    "jsonnet_lint": {
        "kind": "file",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_jsonnet_format": {
        "capability": "format",
        "doc": "Additive Jsonnet format family aspect (jsonnetfmt).",
    },
    "real_jsonnet_lint": {
        "capability": "lint",
        "doc": "Additive Jsonnet lint family aspect (jsonnet-lint).",
    },
}

HOOK_ORDER = ["jsonnetfmt", "jsonnet_lint"]

HOOKS = {
    "jsonnetfmt": default_files_hook(["jsonnet", "libsonnet", "json"]),
    "jsonnet_lint": default_files_hook(["jsonnet", "libsonnet", "json"]),
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "jsonnet",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_jsonnet_format_aspect = real_make_aspect(_CFG, "real_jsonnet_format")

real_jsonnet_lint_aspect = real_make_aspect(_CFG, "real_jsonnet_lint")
