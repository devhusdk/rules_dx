"""Julia documentation shard aspect."""

load("@rules_julia//julia:julia_info.bzl", _JuliaInfo = "JuliaInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")
load("//tools/docs/julia:shard.bzl", "julia_shard_action")

visibility(["//core/quality/testdata", "//julia/private"])

JULIA_DOCS_ATTRS = DOCS_ATTRS | {"docs_module": attr.string(doc = "Name of the root module the API reference documents; defaults to the name of the library.")}

def _julia_docs_shard(target, ctx, module, package):
    if _JuliaInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    info = target[_JuliaInfo]
    if not info.srcs:
        return None
    return julia_shard_action(ctx, info.srcs, info.transitive_srcs, module, package, "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._julia_driver).files_to_run, helper_target(ctx.attr._julia_extract).files_to_run)

def _real_julia_docs_aspect_impl(target, ctx):
    module = docs_option(ctx, "module", ctx.label.name)
    package = docs_option(ctx, "package", module)
    action = _julia_docs_shard(target, ctx, module, package)
    return docs_shard_groups(ctx, action.shard, groups = action.groups, package = package) if action else []

real_julia_docs_aspect = aspect(
    implementation = _real_julia_docs_aspect_impl,
    doc = "Puts the Julia docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("julia"),
    attrs = {
        "_julia_driver": helper_attr("julia_doc_dump"),
        "_julia_extract": helper_attr("julia_extract"),
    },
    fragments = ["cpp"],
)

julia_library_docs = docs_rule(real_julia_docs_aspect)
