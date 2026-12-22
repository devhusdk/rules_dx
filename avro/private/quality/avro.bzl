"""Avro real quality aspects."""

load("//avro/private:providers.bzl", "AvroInfo")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "avro_tools": {
        "flag": "avro",
        "fallback": "an avro-tools binary",
        "kind": "setting",
        "resources": "light",
        "shard": "avro",
    },
}

SHARD_SPECS = {
    "real_avro_lint": {
        "capability": "lint",
        "doc": "Additive Avro lint family aspect (avro-tools).",
        "shard": "avro",
    },
    "real_avro_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Avro typecheck family aspect (avro-tools errors only).",
        "shard": "avro",
    },
}

def _avro_tools_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if AvroInfo not in target:
        return real_context()
    return real_context(resolve_lists = [real_resolve_list(target[AvroInfo].transitive_srcs)])

HOOK_ORDER = ["avro_tools"]

HOOKS = {"avro_tools": _avro_tools_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_avro_lint_aspect = real_make_aspect(_CFG, "real_avro_lint")

real_avro_typecheck_aspect = real_make_aspect(_CFG, "real_avro_typecheck")
