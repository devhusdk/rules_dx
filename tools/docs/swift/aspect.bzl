"""Swift documentation shard aspect."""

load("//core/quality:sources.bzl", "language_helper_admits")
load("//swift/private:providers.bzl", "SwiftDocsInfo")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/swift:shard.bzl", "swift_shard_action")

visibility(["//core/quality/testdata", "//swift/private"])

SWIFT_DOCS_ATTRS = DOCS_ATTRS | {"docs_config": attr.string(doc = "Extra configuration identity recorded on every symbol of the API reference.")}

def _swift_docs_shard(target, ctx):
    if SwiftDocsInfo not in target or DocsShardInfo in target or ctx.label.name.endswith("_upstream"):
        return None
    info = target[SwiftDocsInfo]
    if len(info.graphs) != 1 or not info.srcs:
        return None
    return swift_shard_action(ctx, info, docs_package(ctx), docs_option(ctx, "config", ""), "_dx_docs/" + ctx.label.name, ctx.executable._swift_extract)

def _real_swift_docs_aspect_impl(target, ctx):
    action = _swift_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_swift_docs_aspect = aspect(
    implementation = _real_swift_docs_aspect_impl,
    doc = "Puts the Swift docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("swift"),
    attrs = {
        "_swift_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:swift_extract"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
)

swift_library_docs = docs_rule(real_swift_docs_aspect)
