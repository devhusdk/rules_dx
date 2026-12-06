"""Schema and code generation real quality aspects (Cap'n Proto, FlatBuffers, Avro, Thrift)."""

load("//avro/private:providers.bzl", "AvroInfo")
load("//capnproto/private:providers.bzl", "CapnprotoInfo")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")
load("//flatbuffers:defs.bzl", "FlatBuffersInfo")
load("//thrift:defs.bzl", "ThriftInfo")

visibility("public")

TOOLS = {
    "capnp": {
        "attr": attr.label(default = "//config:tool_capnp", allow_files = True, cfg = "exec", executable = True),
        "engine": "split",
        "fallback": " to a capnp binary",
        "kind": "setting",
        "resources": "light",
        "shard": "capnp",
        "split_typecheck": True,
    },
    "flatc": {
        "attr": attr.label(default = "//config:tool_flatc", allow_files = True, cfg = "exec", executable = True),
        "engine": "split",
        "fallback": " to a flatc binary",
        "kind": "setting",
        "resources": "light",
        "shard": "flatbuffers",
        "split_typecheck": True,
    },
    "avro_tools": {
        "attr": attr.label(default = "//config:tool_avro", allow_files = True, cfg = "exec", executable = True),
        "engine": "split",
        "fallback": " to an avro-tools binary",
        "kind": "setting",
        "resources": "light",
        "shard": "avro",
        "split_typecheck": True,
    },
    "thrift": {
        "attr": attr.label(default = "//config:tool_thrift", allow_files = True, cfg = "exec", executable = True),
        "engine": "split",
        "fallback": " to a thrift binary",
        "kind": "setting",
        "resources": "light",
        "shard": "thrift",
        "split_typecheck": True,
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

def _flatc_line(f):
    ws_path = f.short_path
    if ws_path.startswith("../"):
        ws_path = "_external/" + ws_path[3:]
    if ".." in ws_path.split("/"):
        return None
    return ws_path + "\t" + f.path

def _flatc_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if FlatBuffersInfo not in target:
        return real_context()
    return real_context(resolve_lists = [real_resolve_list(target[FlatBuffersInfo].transitive_srcs, map_each = _flatc_line)])

def _exec_line(f):
    return f.path + "\t" + f.path

def _capnp_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if CapnprotoInfo not in target:
        return real_context()
    info = target[CapnprotoInfo]
    return real_context(resolve_lists = [real_resolve_list(info.staged, map_each = _exec_line, strip_roots = info.stage_roots)])

def _thrift_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if ThriftInfo not in target:
        return real_context()
    info = target[ThriftInfo]
    return real_context(resolve_lists = [real_resolve_list(info.staged, map_each = _exec_line, strip_roots = info.stage_roots)])

def _avro_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if AvroInfo not in target:
        return real_context()
    return real_context(resolve_lists = [real_resolve_list(target[AvroInfo].transitive_srcs)])

HOOK_ORDER = ["capnp", "flatc", "thrift", "avro_tools"]

HOOKS = {"capnp": _capnp_hook, "flatc": _flatc_hook, "thrift": _thrift_hook, "avro_tools": _avro_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_avro_lint_aspect = real_make_aspect(_CFG, "real_avro_lint")

real_avro_typecheck_aspect = real_make_aspect(_CFG, "real_avro_typecheck")

real_capnp_lint_aspect = real_make_aspect(_CFG, "real_capnp_lint")

real_capnp_typecheck_aspect = real_make_aspect(_CFG, "real_capnp_typecheck")

real_flatbuffers_lint_aspect = real_make_aspect(_CFG, "real_flatbuffers_lint")

real_flatbuffers_typecheck_aspect = real_make_aspect(_CFG, "real_flatbuffers_typecheck")

real_thrift_lint_aspect = real_make_aspect(_CFG, "real_thrift_lint")

real_thrift_typecheck_aspect = real_make_aspect(_CFG, "real_thrift_typecheck")
