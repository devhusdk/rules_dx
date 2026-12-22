"""Cap'n Proto real quality aspects."""

load("//capnproto/private:providers.bzl", "CapnprotoInfo")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_exec_line", "real_make_aspect", "real_member", "real_resolve_list")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "capnp": {
        "fallback": "a capnp binary",
        "kind": "setting",
        "resources": "tiny",
        "shard": "capnp",
    },
}

SHARD_SPECS = {
    "real_capnp_lint": {
        "capability": "lint",
        "doc": "Additive Cap'n Proto lint family aspect (capnp).",
        "shard": "capnp",
    },
    "real_capnp_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Cap'n Proto typecheck family aspect (capnp errors only).",
        "shard": "capnp",
    },
}

def _capnp_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if CapnprotoInfo not in target:
        return real_context()
    info = target[CapnprotoInfo]
    return real_context(resolve_lists = [real_resolve_list(info.staged, map_each = real_exec_line, strip_roots = info.stage_roots)])

HOOK_ORDER = ["capnp"]

HOOKS = {"capnp": _capnp_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_capnp_lint_aspect = real_make_aspect(_CFG, "real_capnp_lint")

real_capnp_typecheck_aspect = real_make_aspect(_CFG, "real_capnp_typecheck")
