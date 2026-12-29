"""The patch files among a set of sources."""

visibility(["//patches"])

def _patch_files_impl(ctx):
    found = depset([file for file in ctx.files.srcs if file.extension == "patch"])
    return DefaultInfo(files = found, runfiles = ctx.runfiles(transitive_files = found))

patch_files = rule(
    implementation = _patch_files_impl,
    attrs = {"srcs": attr.label_list(allow_files = True)},
    doc = "Keeps the .patch files of srcs.",
)
