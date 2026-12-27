"""Zig documentation shard aspect."""

load("@rules_zig//zig/private/providers:zig_module_info.bzl", _ZigModuleInfo = "ZigModuleInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/zig:defs.bzl", "zig_shard_action")

visibility(["//core/quality/testdata", "//zig/private"])

ZIG_DOCS_ATTRS = DOCS_ATTRS

def _zig_docs_shard(target, ctx):
    if _ZigModuleInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary") or ctx.label.name.endswith("_upstream"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension == "zig"]
    if not own:
        return None
    return zig_shard_action(ctx, own, docs_package(ctx), "", "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._zig_dump).files_to_run, helper_target(ctx.attr._zig_extract).files_to_run).shard

def _real_zig_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _zig_docs_shard(target, ctx))

real_zig_docs_aspect = aspect(
    implementation = _real_zig_docs_aspect_impl,
    doc = "Puts the Zig docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("zig"),
    attrs = {
        "_zig_dump": helper_attr("zig_doc_dump"),
        "_zig_extract": helper_attr("zig_extract"),
    },
    fragments = ["cpp"],
)

zig_library_docs = docs_rule(real_zig_docs_aspect)
