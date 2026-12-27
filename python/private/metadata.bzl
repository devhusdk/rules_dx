"""Package metadata of a project that uv would install."""

load("@rules_py//py:defs.bzl", _py_library = "py_library")

visibility(["//python"])

def _dist_info_impl(ctx):
    folder = "{}/{}-{}.dist-info/".format(ctx.attr.folder, ctx.attr.distribution.replace("-", "_").replace(".", "_"), ctx.attr.version)
    metadata = ctx.actions.declare_file(folder + "METADATA")
    ctx.actions.write(metadata, "Metadata-Version: 2.1\nName: {}\nVersion: {}\n".format(ctx.attr.distribution, ctx.attr.version))
    files = [metadata]
    if ctx.attr.entry_points:
        entry_points = ctx.actions.declare_file(folder + "entry_points.txt")
        ctx.actions.write(entry_points, "\n".join([
            "[{}]\n{}\n".format(group, "\n".join(lines))
            for group, lines in ctx.attr.entry_points.items()
        ]))
        files.append(entry_points)
    return [DefaultInfo(files = depset(files))]

_dist_info = rule(
    implementation = _dist_info_impl,
    attrs = {
        "distribution": attr.string(mandatory = True),
        "entry_points": attr.string_list_dict(),
        "folder": attr.string(mandatory = True),
        "version": attr.string(mandatory = True),
    },
    doc = "Writes the dist-info folder that importlib.metadata reads.",
)

def python_metadata(name, *, distribution, version, entry_points = {}, visibility = None, **kwargs):
    """Makes importlib.metadata find the project, its version and its entry points in whatever depends on this target."""
    _dist_info(
        name = name + "_dist_info",
        distribution = distribution,
        entry_points = entry_points,
        folder = name + "_site",
        version = version,
        visibility = ["//visibility:private"],
        **kwargs,
    )
    _py_library(
        name = name,
        data = [":" + name + "_dist_info"],
        imports = [name + "_site"],
        visibility = visibility,
        **kwargs,
    )
