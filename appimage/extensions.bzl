"""The appimage module extension."""

load("//appimage/private:repos.bzl", "HUB_NAME", "runtimes_repo")

def _extension_impl(mctx):
    runtimes_repo(name = HUB_NAME)
    return mctx.extension_metadata(reproducible = True)

appimage = module_extension(
    implementation = _extension_impl,
    doc = "Declares the pinned AppImage runtime repository.",
)
