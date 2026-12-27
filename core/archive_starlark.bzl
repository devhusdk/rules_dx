"""Repository rule that copies the Starlark files of pinned archives, so tests read them without loading their packages."""

visibility(["//core/private", "//core/tests"])

_BUILD = """exports_files(["archives.json"])

filegroup(
    name = "srcs",
    srcs = glob(["**/*.bzl", "**/*.scl"], allow_empty = True),
    visibility = ["//visibility:public"],
)
"""

def copy_starlark(rctx):
    """Copies the .bzl and .scl files of each root's repository, watching all repositories at once and then all files at once."""
    rctx.watch(*rctx.attr.roots.keys())
    copies = {}
    for marker, name in rctx.attr.roots.items():
        root = rctx.path(marker).dirname
        for _ in marker.package.split("/") if marker.package else []:
            root = root.dirname
        pending = [(root, name)]
        for _ in range(1000000):
            if not pending:
                break
            dir, copy = pending.pop()
            for child in dir.readdir():
                target = "{}/{}".format(copy, child.basename)
                if child.is_dir:
                    pending.append((child, target))
                elif child.basename.endswith((".bzl", ".scl")):
                    copies[target] = child
    rctx.watch(*copies.values())
    for target, source in copies.items():
        rctx.file(target, rctx.read(source), executable = False)

def _archive_starlark_impl(rctx):
    copy_starlark(rctx)
    rctx.file("archives.json", json.encode(rctx.attr.archives), executable = False)
    rctx.file("BUILD.bazel", _BUILD, executable = False)
    return rctx.repo_metadata(reproducible = False)

archive_starlark = repository_rule(
    implementation = _archive_starlark_impl,
    doc = "Copies every .bzl and .scl file of each root's repository under <name>/ and lists all pinned archives in archives.json.",
    attrs = {
        "archives": attr.string_list(doc = "Names of every pinned archive."),
        "roots": attr.label_keyed_string_dict(doc = "A file of each repository to the directory its files are copied under."),
    },
)
