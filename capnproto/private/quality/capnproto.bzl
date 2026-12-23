"""Cap'n Proto real quality aspects."""

load("//capnproto/private:providers.bzl", "CapnprotoInfo")
load("//core:stage.bzl", "schema_exec_line")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "capnp": {
        "fallback": "a capnp binary",
        "kind": "setting",
        "resources": "tiny",
    },
}

def _capnp_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if CapnprotoInfo not in target:
        return real_context()
    info = target[CapnprotoInfo]
    return real_context(resolve_lists = [real_resolve_list(info.staged, map_each = schema_exec_line, entries = info.transitive_imports)])

HOOK_ORDER = ["capnp"]

HOOKS = {"capnp": _capnp_hook}

_CFG = real_config(
    tools = TOOLS,
    shard = "capnp",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_capnp_lint_aspect = real_make_aspect(_CFG, "real_capnp_lint")

real_capnp_typecheck_aspect = real_make_aspect(_CFG, "real_capnp_typecheck")
