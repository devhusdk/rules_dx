"""The pinned 7-Zip extractor of the host, which rules_ruby unpacks the RubyInstaller arm64 archive with."""

load("//core:seven_zip.bzl", "seven_zip_extractors", "seven_zip_fetch")
load("//core/pins:dx_seven_zip.bzl", "DATA")

visibility("private")

def _ruby_seven_zip_impl(rctx):
    rctx.symlink(seven_zip_fetch(rctx, seven_zip_extractors(DATA["cells"]), "extractor"), "7z.exe")
    rctx.file("BUILD.bazel", "exports_files([\"7z.exe\"])\n", executable = False)
    return rctx.repo_metadata(reproducible = False)

ruby_seven_zip = repository_rule(
    implementation = _ruby_seven_zip_impl,
    doc = "Links the pinned 7-Zip extractor of the host as 7z.exe, a name that runs on every host, so rules_ruby gets it as a label instead of loading core/seven_zip.bzl.",
)
