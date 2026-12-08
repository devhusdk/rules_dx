"""The appimage module extension."""

load("//appimage/private:repos.bzl", "HUB_NAME", "tools_repo")

def _extension_impl(mctx):
    tools_repo(name = HUB_NAME, os = mctx.os.name, arch = mctx.os.arch)
    return mctx.extension_metadata(reproducible = True)

appimage = module_extension(
    implementation = _extension_impl,
    doc = "Declares the pinned AppImage tool repository.",
)
