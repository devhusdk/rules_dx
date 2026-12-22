"""The dx_platforms module extension."""

load(":hub.bzl", "platforms_hub")

visibility(["//platforms/..."])

def _dx_platforms_impl(mctx):
    platforms_hub(name = "dx_platforms")
    return mctx.extension_metadata(reproducible = True)

dx_platforms = module_extension(
    implementation = _dx_platforms_impl,
    doc = "Writes the @dx_platforms repository.",
)
