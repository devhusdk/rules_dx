"""Language-neutral docs aspect for sites, API trees and ready-made shards."""

load("//tools/docs/ir:shard.bzl", "DocsShardInfo")
load("//tools/docs/site:render.bzl", "DocsApiInfo", "DocsSiteInfo")

visibility(["//core/quality/testdata", "//tools/docs/site"])

def _real_docs_aspect_impl(target, ctx):
    """Declares every group dx docs requests even when empty, since Bazel warns about a requested group that no target has."""
    results = []
    sites = []
    if DocsSiteInfo in target:
        tree = target[DocsSiteInfo].tree
        manifest = ctx.actions.declare_file(ctx.label.name + ".dx_docs_site")
        ctx.actions.write(manifest, tree.path)
        results.append(tree)
        sites.append(manifest)
    if DocsApiInfo in target:
        api = target[DocsApiInfo]
        results += [api.api, api.records, api.summary, api.tree]
    if DocsShardInfo in target:
        results.append(target[DocsShardInfo].shard)
    return [OutputGroupInfo(
        dx_docs_shards = depset(),
        dx_docs_sites = depset(sites),
        dx_results = depset(results),
    )]

real_docs_aspect = aspect(
    implementation = _real_docs_aspect_impl,
    doc = "Puts the docs sites, API trees and ready-made shards of a target in dx_results and a manifest naming each site tree in dx_docs_sites.",
)
