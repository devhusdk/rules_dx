"""Thrift real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_exec_line", "real_make_aspect", "real_member", "real_resolve_list")
load("//thrift/private:defs.bzl", "ThriftInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "thrift": {
        "fallback": "a thrift binary",
        "kind": "setting",
        "resources": "tiny",
        "shard": "thrift",
    },
}

SHARD_SPECS = {
    "real_thrift_lint": {
        "capability": "lint",
        "doc": "Additive Thrift lint family aspect (thrift).",
        "shard": "thrift",
    },
    "real_thrift_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Thrift typecheck family aspect (thrift errors only).",
        "shard": "thrift",
    },
}

def _thrift_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if ThriftInfo not in target:
        return real_context()
    info = target[ThriftInfo]
    return real_context(resolve_lists = [real_resolve_list(info.staged, map_each = real_exec_line, strip_roots = info.stage_roots)])

HOOK_ORDER = ["thrift"]

HOOKS = {"thrift": _thrift_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_thrift_lint_aspect = real_make_aspect(_CFG, "real_thrift_lint")

real_thrift_typecheck_aspect = real_make_aspect(_CFG, "real_thrift_typecheck")
