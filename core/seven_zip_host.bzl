"""The repository of the pinned 7-Zip extractor of the host."""

load("@dx_pins_data//:dx_seven_zip.bzl", "DATA")
load(":seven_zip.bzl", "seven_zip_extractors", "seven_zip_fetch")

visibility("private")

def _seven_zip_host_impl(rctx):
    rctx.symlink(seven_zip_fetch(rctx, seven_zip_extractors(DATA["cells"]), "extractor"), "7z.exe")
    rctx.file("BUILD.bazel", "exports_files([\"7z.exe\"])\n", executable = False)
    return rctx.repo_metadata(reproducible = False)

seven_zip_host = repository_rule(
    implementation = _seven_zip_host_impl,
    doc = "Links the pinned 7-Zip extractor of the host as 7z.exe, a name that runs on every host, so another repository rule can run it by label and never has to delete a program it just ran, which Windows refuses.",
)
