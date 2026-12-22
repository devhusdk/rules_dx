"""Narrows a set of source files to the entry `.bzl` files of public packages."""

visibility("private")

_PUBLIC_BZL_BASENAMES = ("defs.bzl", "extensions.bzl", "repositories.bzl")

_NON_PUBLIC_PACKAGES = ("private", "tests", "tools")

def _public_bzl_impl(ctx):
    files = [
        file
        for file in ctx.files.srcs
        if file.basename in _PUBLIC_BZL_BASENAMES and
           file.owner.package and
           "/" not in file.owner.package and
           file.owner.package not in _NON_PUBLIC_PACKAGES and
           file.short_path == file.owner.package + "/" + file.basename
    ]
    return [DefaultInfo(files = depset(files))]

public_bzl = rule(
    implementation = _public_bzl_impl,
    doc = "Passes on only the `defs.bzl`, `extensions.bzl` and `repositories.bzl` files of the top-level packages in `srcs` outside `tools/`.",
    attrs = {
        "srcs": attr.label_list(
            allow_files = True,
            doc = "Targets whose files include the public `.bzl` files.",
        ),
    },
)
