"""Swift API reference shards from the symbol graphs of the toolchain's swift-symbolgraph-extract."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility(["//tools/docs/swift"])

def swift_shard_action(ctx, info, package, config, stem, extract_tool):
    """Extracts the DocIr shard of one Swift library from its symbol graph and its own sources."""
    graph = info.graphs[0]
    own = sorted(info.srcs, key = lambda f: f.path)
    manifest = srcs_manifest(ctx, stem, own)
    flags = [
        ("--graphs", graph.symbol_graph_dir.path),
        ("--sources", manifest),
        ("--module", graph.module_name),
        ("--package", package),
    ] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "swift_extract", "Swift", flags, depset(own + [graph.symbol_graph_dir, manifest]))
    return struct(groups = {"srcs_manifest": depset([manifest])}, shard = shard)
