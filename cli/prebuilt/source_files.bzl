"""Creates @dx_source_files, the prebuilt archive of the files rules_dx pins on the source host of GitHub, each at <sha256>/<file name>; empty while prebuilt.json does not pin it."""

load("//core:pinned_archive.bzl", "pinned_archive")
load("//core:repo.bzl", "hub_repo")
load(":hub.bzl", "archive_pin", "read_prebuilt")

visibility("private")

_NAME = "dx_source_files"

def _dx_source_files_impl(mctx):
    prebuilt = json.decode(mctx.read(Label(":prebuilt.json")))
    error = read_prebuilt(prebuilt).error
    if error:
        fail(error)
    pin = archive_pin(prebuilt, "source_files", "any")
    files = {"BUILD.bazel": ""}
    if pin:
        pinned_archive(name = _NAME, files = files, sha256 = pin.sha256, type = "tar.gz", urls = pin.urls)
    else:
        hub_repo(name = _NAME, files = files)
    return mctx.extension_metadata(reproducible = True)

dx_source_files = module_extension(
    implementation = _dx_source_files_impl,
    doc = "Creates @dx_source_files, which //core:fetch.bzl copies pinned source files from.",
)
