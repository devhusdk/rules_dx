"""Runs protoc over the direct sources of one proto_library."""

load("//core:platform_key.bzl", "path_list_separator")
load("//core:rlocation.bzl", "file_path")
load(":paths.bzl", "proto_import_paths")

visibility(["//cc/private", "//csharp/private", "//java/private", "//kotlin/private", "//python/private", "//typescript/private"])

def declare_beside_protos(actions, info, suffix):
    """Declares one output beside each direct source of a ProtoInfo, with suffix in place of .proto."""
    return [actions.declare_file(src.basename.removesuffix(".proto") + suffix, sibling = src) for src in info.direct_sources]

def run_protoc(actions, info, args, windows, **kwargs):
    """Runs protoc on the direct sources of a ProtoInfo. args holds the generator's flags, windows is whether the exec platform is Windows, and kwargs go to actions.run."""
    descriptors = info.transitive_descriptor_sets
    args.add_joined("--descriptor_set_in", descriptors, join_with = path_list_separator(windows), format_each = "%s", omit_if_empty = True, map_each = file_path)
    args.add_all(proto_import_paths(info))
    args.use_param_file("@%s")
    args.set_param_file_format("multiline")
    actions.run(
        arguments = [args],
        inputs = descriptors,
        **kwargs,
    )
