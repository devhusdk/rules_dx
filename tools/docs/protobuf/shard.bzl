"""Protobuf schema reference shards read from protoc's descriptor set and its source info."""

load("//core:platform_key.bzl", "path_list_separator")
load("//core:rlocation.bzl", "file_path", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility("private")

PROTO_TOOLCHAIN = "@protobuf//bazel/private:proto_toolchain_type"

def _root_relative(src, root):
    path = src.path
    if root and path.startswith(root + "/"):
        path = path[len(root) + 1:]
    return path

def protobuf_shard_action(ctx, proto_info, protoc, windows, package, stem, extract_tool):
    """Runs protoc and the extractor for one proto_library."""
    root = proto_info.proto_source_root
    sources = proto_info.direct_sources
    descriptor_sets = proto_info.transitive_descriptor_sets
    descriptor = ctx.actions.declare_file(stem + ".descriptor.pb")
    names = [_root_relative(src, root) for src in sources]
    args = ctx.actions.args()
    args.add("--proto_path=" + (root if root else "."))
    args.add_joined("--descriptor_set_in", descriptor_sets, join_with = path_list_separator(windows), map_each = file_path, omit_if_empty = True)
    args.add("--include_source_info")
    args.add("--descriptor_set_out", descriptor)
    args.add_all(sources)
    ctx.actions.run(
        executable = protoc,
        arguments = [args],
        inputs = depset(sources, transitive = [descriptor_sets]),
        outputs = [descriptor],
        mnemonic = "DxDocsProtoc",
        toolchain = None,
        progress_message = "Reading Protobuf docs for %{label}",
    )

    flags = [("--descriptor", descriptor), ("--package", package)]
    for name, src in zip(names, sources):
        flags.append(("--src", name + "=" + repo_relative_path(src.short_path)))
        if not src.is_source:
            flags.append(("--generated", name))
    shard = extract_shard_action(ctx, extract_tool, stem, "protobuf_extract", "Protobuf", flags, [descriptor])
    return struct(shard = shard, descriptor = descriptor)
