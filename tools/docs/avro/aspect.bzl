"""Avro documentation shard aspect."""

load("//avro/private:providers.bzl", _AvroInfo = "AvroInfo")
load("//core/quality:quality_tool.bzl", "quality_tool_executable")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/avro:defs.bzl", "avro_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")

visibility(["//avro/private", "//core/quality/testdata"])

AVRO_DOCS_ATTRS = DOCS_ATTRS

def _avro_docs_shard(target, ctx):
    if _AvroInfo not in target or DocsShardInfo in target:
        return None
    info = target[_AvroInfo]
    if not info.direct_srcs:
        return None
    return avro_shard_action(ctx, info.direct_srcs, info.transitive_srcs, quality_tool_executable(ctx.attr._avro_tools, "avro"), docs_package(ctx), "_dx_docs/" + ctx.label.name, ctx.executable._avro_extract).shard

def _real_avro_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _avro_docs_shard(target, ctx))

real_avro_docs_aspect = aspect(
    implementation = _real_avro_docs_aspect_impl,
    doc = "Puts the Avro docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("avro"),
    attrs = {
        "_avro_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:avro_extract"),
            executable = True,
        ),
        "_avro_tools": attr.label(default = Label("//config:tool_avro")),
    },
    fragments = ["cpp"],
)

avro_library_docs = docs_rule(real_avro_docs_aspect)
