"""Module extension for d/private/toolchain."""

load("//core:hub.bzl", "render_probe_hub")
load("//core:repo.bzl", "hub_repo")
load(":archives.bzl", "ldc_repo")
load(":pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS", "LDC_VERSION")
load(":repos.bzl", "HUB_NAME", "cross_build", "ldc_pin", "ldc_repository_name")

visibility("private")

def _d_impl(mctx):
    for cell in sorted(LDC_CELLS.keys()):
        ldc_repo(name = ldc_repository_name(cell), pin = ldc_pin(cell), version = LDC_VERSION)
    for name, cross in sorted(LDC_CROSS_CELLS.items()):
        hub_repo(name = ldc_repository_name(name), files = {"BUILD.bazel": cross_build(cross)})
    toolchains = {cell: "@" + ldc_repository_name(cell) + "//:toolchain" for cell in sorted(LDC_CELLS | LDC_CROSS_CELLS)}
    hub_repo(name = HUB_NAME, files = {"BUILD.bazel": render_probe_hub(toolchains, "@rules_dx//d/private:probe")})
    return mctx.extension_metadata(reproducible = True)

d = module_extension(
    implementation = _d_impl,
    doc = "Creates the pinned LDC compilers, the cross cells and the hub of their toolchains.",
)
