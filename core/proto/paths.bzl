"""Paths shared by the rules that run protoc over one proto_library."""

visibility(["//cc/private", "//core/tests", "//csharp/private", "//python/private", "//typescript/private"])

def proto_import_paths(info):
    """Returns the import path of each direct source of a ProtoInfo."""
    paths = []
    for src in info.direct_sources:
        root = info.proto_source_root.removeprefix(src.root.path).removeprefix("/")
        paths.append(src.path.removeprefix(src.root.path).removeprefix("/").removeprefix(root + "/"))
    return paths

def proto_root(bin_dir, info):
    """Returns the directory below bin_dir that the import paths of a ProtoInfo start in, or an empty string for bin_dir itself."""
    root = info.proto_source_root.removeprefix(bin_dir).removeprefix("/")
    return "" if root == "." else root

def proto_out_dir(bin_dir, info):
    """Returns the protoc output directory that puts each output beside its source under bin_dir."""
    root = proto_root(bin_dir, info)
    return bin_dir + "/" + root if root else bin_dir
