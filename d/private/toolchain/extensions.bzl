"""Module extension for d/private/toolchain."""

load("//core:repo.bzl", "hub_repo")
load(":archives.bzl", "ldc_repo")
load(":pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS", "LDC_VERSION")
load(":repos.bzl", "cross_build", "ldc_pin", "ldc_repository_name")

visibility(["//d"])

def _d_impl(mctx):
    for cell in sorted(LDC_CELLS.keys()):
        ldc_repo(name = ldc_repository_name(cell), pin = ldc_pin(cell), version = LDC_VERSION)
    for name, cross in sorted(LDC_CROSS_CELLS.items()):
        hub_repo(name = ldc_repository_name(name), files = {"BUILD.bazel": cross_build(cross)})
    return mctx.extension_metadata(reproducible = True)

d = module_extension(
    implementation = _d_impl,
    doc = "Creates the pinned LDC compilers and the cross cells.",
)
