"""Module extension for d/private/toolchain."""

load("//cli/prebuilt:hub.bzl", "read_prebuilt")
load("//core:hub.bzl", "render_probe_hub")
load("//core:repo.bzl", "hub_repo")
load(":archives.bzl", "ldc_repo")
load(":pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS", "LDC_VERSION")
load(":repos.bzl", "HUB_NAME", "cross_build", "ldc_pin", "ldc_release_repository_name", "ldc_repository_name", "ldc_runtime_archive")

visibility("private")

def _d_impl(mctx):
    prebuilt = json.decode(mctx.read(Label("//cli/prebuilt:prebuilt.json")))
    error = read_prebuilt(prebuilt).error
    if error:
        fail(error)
    patches = [patch for module in mctx.modules for tag in module.tags.imports for patch in tag.patches]
    for cell in sorted(LDC_CELLS.keys()):
        release = ldc_release_repository_name(cell)
        archive = ldc_runtime_archive(prebuilt, cell)
        ldc_repo(name = release, pin = ldc_pin(cell), version = LDC_VERSION)
        ldc_repo(
            name = ldc_repository_name(cell),
            patches = patches,
            pin = ldc_pin(cell),
            release = release if archive else "",
            runtime_archive = json.encode({"sha256": archive.sha256, "urls": archive.urls}) if archive else "",
            version = LDC_VERSION,
        )
    for name, cross in sorted(LDC_CROSS_CELLS.items()):
        hub_repo(name = ldc_repository_name(name), files = {"BUILD.bazel": cross_build(cross)})
    toolchains = {cell: "@" + ldc_repository_name(cell) + "//:toolchain" for cell in sorted(LDC_CELLS | LDC_CROSS_CELLS)}
    hub_repo(name = HUB_NAME, files = {"BUILD.bazel": render_probe_hub(toolchains, "@rules_dx//d/private:probe")})
    return mctx.extension_metadata(reproducible = True)

d = module_extension(
    implementation = _d_impl,
    tag_classes = {"imports": tag_class(
        doc = "Changes the imported sources of the compilers that builds use. The whole releases stay as published.",
        attrs = {"patches": attr.label_list(mandatory = True, doc = "Patches to the import directory, applied with strip 1.")},
    )},
    doc = "Creates the pinned LDC compilers, the cross cells and the hub of their toolchains.",
)
