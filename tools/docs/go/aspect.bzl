"""Go documentation shard aspect."""

load("@rules_go//go:def.bzl", "GoInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/go:defs.bzl", "go_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")

visibility(["//core/quality/testdata", "//go/private"])

GO_DOCS_ATTRS = DOCS_ATTRS

def _real_go_docs_aspect_impl(target, ctx):
    if GoInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    info = target[GoInfo]
    if not info.importpath:
        return []
    action = go_shard_action(ctx, info, docs_option(ctx, "package", ""), "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._driver).files_to_run, helper_target(ctx.attr._go_extract).files_to_run)
    return docs_shard_groups(ctx, action.shard, package = action.package)

real_go_docs_aspect = aspect(
    implementation = _real_go_docs_aspect_impl,
    doc = "Puts the Go docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("go"),
    attrs = {
        "_driver": helper_attr("godoc_json"),
        "_go_extract": helper_attr("go_extract"),
    },
    fragments = ["cpp"],
)

go_library_docs = docs_rule(real_go_docs_aspect)
