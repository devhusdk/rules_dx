"""FlatBuffers real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")
load("//core/quality/private:native_config_impl.bzl", "native_config_scratch_rel")
load("//flatbuffers/private:defs.bzl", "FlatBuffersInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "flatc": {
        "fallback": "a flatc binary",
        "kind": "setting",
        "resources": "tiny",
        "shard": "flatbuffers",
    },
}

SHARD_SPECS = {
    "real_flatbuffers_lint": {
        "capability": "lint",
        "doc": "Additive FlatBuffers lint family aspect (flatc).",
        "shard": "flatbuffers",
    },
    "real_flatbuffers_typecheck": {
        "capability": "typecheck",
        "doc": "Additive FlatBuffers typecheck family aspect (flatc errors only).",
        "shard": "flatbuffers",
    },
}

def _flatc_line(f):
    ws_path = native_config_scratch_rel(f.short_path)
    if ws_path == None:
        return None
    return ws_path + "\t" + f.path

def _flatc_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if FlatBuffersInfo not in target:
        return real_context()
    return real_context(resolve_lists = [real_resolve_list(target[FlatBuffersInfo].transitive_srcs, map_each = _flatc_line)])

HOOK_ORDER = ["flatc"]

HOOKS = {"flatc": _flatc_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_flatbuffers_lint_aspect = real_make_aspect(_CFG, "real_flatbuffers_lint")

real_flatbuffers_typecheck_aspect = real_make_aspect(_CFG, "real_flatbuffers_typecheck")
