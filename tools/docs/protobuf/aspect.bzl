"""Protobuf documentation shard aspect."""

load("@protobuf//bazel/common:proto_info.bzl", "ProtoInfo")
load("//cli/exec_os:defs.bzl", "ExecOsInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_rule", "docs_shard_groups")
load("//tools/docs/protobuf:defs.bzl", "PROTO_TOOLCHAIN", "protobuf_shard_action")

visibility(["//core/quality/testdata", "//protobuf/private"])

PROTOBUF_DOCS_ATTRS = DOCS_ATTRS

def _protobuf_docs_shard(target, ctx):
    if ProtoInfo not in target or DocsShardInfo in target:
        return None
    proto_info = target[ProtoInfo]
    toolchain = ctx.toolchains[PROTO_TOOLCHAIN]
    if not proto_info.direct_sources or toolchain == None:
        return None
    return protobuf_shard_action(ctx, proto_info, toolchain.proto.proto_compiler, ctx.attr._exec_os[ExecOsInfo].windows, ctx.label.name, "_dx_docs/" + ctx.label.name, ctx.executable._protobuf_extract).shard

def _real_protobuf_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _protobuf_docs_shard(target, ctx))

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
