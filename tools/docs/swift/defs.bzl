"""Swift API reference shards from the symbol graphs of the toolchain's swift-symbolgraph-extract."""

load("//core:rlocation.bzl", "repo_relative_path")
load("//swift/private:providers.bzl", "SwiftDocsInfo")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "extract_shard_action", "srcs_manifest_line")

visibility(["//..."])

def swift_shard_action(ctx, info, package, config, stem, extract_tool):
    """Extracts the DocIr shard of one Swift library from its symbol graph and its own sources."""
    if len(info.graphs) != 1:
        fail("swift_doc_shard " + str(ctx.label) + ": want exactly one symbol graph, got " + str(len(info.graphs)))
    graph = info.graphs[0]
    own = sorted(info.srcs, key = lambda f: f.path)
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(manifest, "".join([srcs_manifest_line(f.path, repo_relative_path(f.short_path), not f.is_source) for f in own]))
    flags = [
        ("--graphs", graph.symbol_graph_dir.path),
        ("--sources", manifest),
        ("--module", graph.module_name),
        ("--package", package),
    ] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "swift_extract", "Swift", flags, depset(own + [graph.symbol_graph_dir, manifest]))
    return struct(shard = shard, srcs_manifest = manifest)

def _swift_doc_shard_impl(ctx):
    lib = ctx.attr.lib
    if not lib[SwiftDocsInfo].srcs:
        fail("swift_doc_shard " + str(ctx.label) + ": lib has no Swift srcs")
    package = ctx.attr.package or lib.label.name
    action = swift_shard_action(ctx, lib[SwiftDocsInfo], package, ctx.attr.config, ctx.label.name, ctx.executable._extract)
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(srcs_manifest = depset([action.srcs_manifest])),
        DocsShardInfo(language = "swift", package = package, shard = action.shard),
    ]

swift_doc_shard = rule(
    doc = "Converts one Swift library's public API into a DocIr shard with the symbol graph of the toolchain's swift-symbolgraph-extract.",
    implementation = _swift_doc_shard_impl,
    attrs = {
        "config": attr.string(doc = "Extra configuration identity recorded on every symbol."),
        "lib": attr.label(
            mandatory = True,
            providers = [SwiftDocsInfo],
            doc = "The swift_library to document.",
        ),
        "package": attr.string(doc = "Package segment of the symbol ids. Defaults to the lib name."),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:swift_extract"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)
