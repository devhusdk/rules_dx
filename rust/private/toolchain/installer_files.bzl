"""Unpacks a pinned Windows installer, in a file of its own so its cache key covers no other rule."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:seven_zip.bzl", "seven_zip_extract")

visibility("private")

_INSTALLER = "installer.exe"

def _installer_files_impl(rctx):
    extractor = rctx.path(rctx.attr._seven_zip)
    rctx.watch(extractor)
    fetch_pinned(rctx, urls = rctx.attr.urls, sha256 = rctx.attr.sha256, download_as = _INSTALLER)
    seven_zip_extract(rctx, extractor, _INSTALLER, "extracted")
    if not rctx.path("extracted/" + rctx.attr.binary).exists:
        fail("{} holds no {}".format(rctx.attr.urls[0], rctx.attr.binary))
    rctx.delete(_INSTALLER)
    rctx.file("BUILD.bazel", rctx.attr.build_file_content, executable = False)
    return rctx.repo_metadata(reproducible = True)

installer_files = repository_rule(
    implementation = _installer_files_impl,
    doc = "Unpacks one pinned Windows installer that is a self-extracting 7-Zip archive, without running it.",
    attrs = {
        "binary": attr.string(mandatory = True, doc = "The browser's path inside the installer."),
        "build_file_content": attr.string(mandatory = True),
        "sha256": attr.string(mandatory = True),
        "urls": attr.string_list(mandatory = True),
        "_seven_zip": attr.label(default = Label("@dx_seven_zip_host//:7z.exe")),
    },
)
