"""Module extension for tools/docs/cc."""

load("//core:repo.bzl", "hub_repo")
load("//core:toolchain.bzl", "cell_archive_rule", "cell_repo")
load(":repos.bzl", "REPOSITORY_NAME", "hub_files")

def _doxygen_impl(module_ctx):
    if len(module_ctx.modules) == 0:
        fail("doxygen: the extension is only reachable from a module graph")
    cells = json.decode(module_ctx.read(Label(":pins.json")))["cells"]
    for cell, pin in cells.items():
        cell_archive_rule(name = cell_repo(REPOSITORY_NAME, cell), build = Label(":doxygen.BUILD.bazel"), pin = json.encode(pin), tool = REPOSITORY_NAME)
    hub_repo(name = REPOSITORY_NAME, files = hub_files(cells.keys()))
    return module_ctx.extension_metadata(reproducible = True)

doxygen = module_extension(
    doc = "Downloads the pinned, checksum-verified Doxygen release of every platform and exposes the exec platform's as @dx_doxygen.",
    implementation = _doxygen_impl,
)
