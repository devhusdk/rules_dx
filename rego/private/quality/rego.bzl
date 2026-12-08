"""Rego real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_resolve_list")
load("//rego/private:providers.bzl", "RegoInfo")

TOOLS = {
    "opa": {
        "attr": attr.label(default = "//config:tool_opa", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "rego",
        "split_typecheck": True,
    },
    "regal": {
        "attr": attr.label(default = "//config:tool_regal", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_regal"),
        "env": [["REGAL_DISABLE_VERSION_CHECK", "1"]],
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "rego",
    },
}

SHARD_SPECS = {
    "real_rego_format": {
        "capability": "format",
        "doc": "Additive Rego format family aspect (opa fmt).",
        "shard": "rego",
    },
    "real_rego_lint": {
        "capability": "lint",
        "doc": "Additive Rego lint family aspect (regal lint).",
        "shard": "rego",
    },
    "real_rego_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Rego typecheck family aspect (opa check).",
        "shard": "rego",
    },
}

def _opa_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if RegoInfo not in target:
        return real_context()
    return real_context(resolve_lists = [real_resolve_list(target[RegoInfo].transitive_srcs, ["rego"])])

HOOK_ORDER = ["opa"]

HOOKS = {
    "opa": _opa_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_rego_format_aspect = real_make_aspect(_CFG, "real_rego_format")

real_rego_lint_aspect = real_make_aspect(_CFG, "real_rego_lint")

real_rego_typecheck_aspect = real_make_aspect(_CFG, "real_rego_typecheck")
