"""The files a GCC repository still holds although the toolchain deletes them."""

load("//cc/private/toolchain:gcc_files.bzl", "GCC_UNUSED_FILES", "GPROFNG_FILES")

visibility("private")

_PREFIX = "{binary_prefix}"

def _gcc_unused_files_impl(rctx):
    root = rctx.path(rctx.attr.gcc).dirname
    for path in GCC_UNUSED_FILES + GPROFNG_FILES:
        parent, _, name = path.rpartition("/")
        for entry in root.get_child(parent).readdir(watch = "yes"):
            if entry.basename == name or (name.startswith(_PREFIX) and entry.basename.endswith(name.removeprefix(_PREFIX))):
                rctx.file("found/{}/{}".format(parent, entry.basename))
    rctx.file("BUILD.bazel", """filegroup(
    name = "files",
    srcs = glob(["found/**"], allow_empty = True),
    visibility = ["//visibility:public"],
)
""")
    return rctx.repo_metadata(reproducible = True)

gcc_unused_files = repository_rule(
    implementation = _gcc_unused_files_impl,
    doc = "Holds one empty file per path that a GCC repository should have deleted and did not.",
    attrs = {"gcc": attr.label(mandatory = True, doc = "The BUILD file of the GCC repository.")},
)
