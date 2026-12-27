"""Zig API reference shards from the pinned compiler's own parser (`std.zig.Ast`)."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility(["//tools/docs/zig"])

def zig_shard_action(ctx, own, package, config, stem, dump_tool, extract_tool):
    """Dumps a Zig library's own sources with `std.zig.Ast` and extracts its DocIr shard."""
    manifest = srcs_manifest(ctx, stem, own)

    dump = ctx.actions.declare_file(stem + ".dump.json")
    args = ctx.actions.args()
    args.add("--out", dump)
    args.add_all(own)
    ctx.actions.run(
        executable = dump_tool,
        arguments = [args],
        inputs = own,
        outputs = [dump],
        mnemonic = "DxDocsZigDump",
        toolchain = None,
        progress_message = "Reading Zig API docs for %{label}",
    )

    flags = [
        ("--dump", dump),
        ("--sources", manifest),
        ("--package", package),
    ] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "zig_extract", "Zig", flags, [dump, manifest])
    return struct(groups = {"dump": depset([dump]), "srcs_manifest": depset([manifest])}, shard = shard)
