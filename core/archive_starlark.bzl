"""Repository rule that copies the Starlark files of pinned archives, so tests read them without loading their packages."""

visibility("private")

_BUILD = """exports_files(["archives.json"])

filegroup(
    name = "srcs",
    srcs = glob(["**/*.bzl", "**/*.scl"], allow_empty = True),
    visibility = ["//visibility:public"],
)
"""

def _archive_starlark_impl(rctx):
    for marker, name in rctx.attr.roots.items():
        root = rctx.path(marker).dirname
        for _ in marker.package.split("/") if marker.package else []:
            root = root.dirname
        prefix = str(root) + "/"
        pending = [root]
        for _ in range(1000000):
            if not pending:
                break
            dir = pending.pop()
            for child in dir.readdir():
                if child.is_dir:
                    pending.append(child)
                elif child.basename.endswith((".bzl", ".scl")):
                    rctx.file("{}/{}".format(name, str(child).removeprefix(prefix)), rctx.read(child), executable = False)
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
