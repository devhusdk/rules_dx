"""Creates @dx_source_file_set, every file rules_dx pins on the source host of GitHub, the content of the source_files archive."""

load("//cli/prebuilt:source_pins.bzl", "pinned_source_files")
load(":source_file_set_repo.bzl", "source_file_set_repo")

visibility("private")

def _source_file_set_impl(mctx):
    files, errors = pinned_source_files(mctx.read(Label("//:license.toml")), mctx.read(Label("//:.bazelversion")))
    if errors:
        fail("\n".join(errors))
    source_file_set_repo(name = "dx_source_file_set", files = files)
    return mctx.extension_metadata(reproducible = True)

source_file_set = module_extension(
    implementation = _source_file_set_impl,
    doc = "Creates @dx_source_file_set, which //tools/prebuilt:source_files packs.",
)
