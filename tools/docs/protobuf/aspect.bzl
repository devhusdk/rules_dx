"""Protobuf documentation shard aspect."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "docs_rule", "docs_shard_groups")
load(":shard.bzl", "PROTO_TOOLCHAIN", "protobuf_shard_action")

visibility(["//core/quality/testdata", "//protobuf/private"])

def _real_protobuf_docs_aspect_impl(target, ctx):
    if ProtoInfo not in target or DocsShardInfo in target:
        return []
    proto_info = target[ProtoInfo]
    toolchain = ctx.toolchains[PROTO_TOOLCHAIN]
    if not proto_info.direct_sources or toolchain == None:
        return []
    action = protobuf_shard_action(ctx, proto_info, toolchain.proto.proto_compiler, ctx.attr._exec_os[ExecOsInfo].windows, ctx.label.name, "_dx_docs/" + ctx.label.name, ctx.executable._protobuf_extract)
    return docs_shard_groups(ctx, action.shard, {"descriptor_set": depset([action.descriptor])})

real_protobuf_docs_aspect = aspect(
    implementation = _real_protobuf_docs_aspect_impl,
    doc = "Puts the Protobuf docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("protobuf"),
    attrs = {
        "_exec_os": attr.label(
            default = Label("//cli/exec_os"),
            cfg = "exec",
            providers = [ExecOsInfo],
        ),
        "_protobuf_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:protobuf_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    toolchains = [
        config_common.toolchain_type(PROTO_TOOLCHAIN, mandatory = False),
    ],
)

protobuf_library_docs = docs_rule(real_protobuf_docs_aspect)
