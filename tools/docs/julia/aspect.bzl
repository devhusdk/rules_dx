"""Julia documentation shard aspect."""

load("@rules_julia//julia:julia_info.bzl", _JuliaInfo = "JuliaInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/julia:defs.bzl", "julia_shard_action")

visibility(["//core/quality/testdata", "//julia/private", "//tools/docs/julia/fixture"])

JULIA_DOCS_ATTRS = DOCS_ATTRS

def _julia_docs_shard(target, ctx):
    if _JuliaInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    info = target[_JuliaInfo]
    if not info.srcs:
        return None
    return julia_shard_action(ctx, info.srcs, info.transitive_srcs, docs_package(ctx), docs_package(ctx), "_dx_docs/" + ctx.label.name, ctx.executable._julia_driver, ctx.executable._julia_extract).shard

def _real_julia_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _julia_docs_shard(target, ctx))

real_julia_docs_aspect = aspect(
    implementation = _real_julia_docs_aspect_impl,
    doc = "Puts the Julia docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("julia"),
    attrs = {
        "_julia_driver": attr.label(
            cfg = "exec",
            default = Label("//tools/docs/julia:doc_dump_tool"),
            executable = True,
        ),
        "_julia_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:julia_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
)

julia_library_docs = docs_rule(real_julia_docs_aspect)
