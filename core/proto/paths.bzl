"""Paths and checks shared by the rules that run protoc over one proto_library."""

visibility(["//core/tests", "//csharp/private", "//python/private", "//typescript/private"])

def proto_import_paths(info):
    """Returns the import path of each direct source of a ProtoInfo."""
    paths = []
    for src in info.direct_sources:
        root = info.proto_source_root.removeprefix(src.root.path).removeprefix("/")
        paths.append(src.path.removeprefix(src.root.path).removeprefix("/").removeprefix(root + "/"))
    return paths

def proto_out_dir(bin_dir, info):
    """Returns the protoc output directory that puts each output beside its source under bin_dir."""
    root = info.proto_source_root.removeprefix(bin_dir).removeprefix("/")
    if root in ("", "."):
        return bin_dir
    return bin_dir + "/" + root

def check_proto_package(ctx, info):
    """Fails when a direct source is outside the package of the generating rule."""
    for src in info.direct_sources:
        if src.owner.repo_name != ctx.label.repo_name or src.owner.package != ctx.label.package:
            fail("%s must be in the package of its proto_library %s" % (ctx.label, ctx.attr.proto.label))
