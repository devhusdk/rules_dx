"""Hermetic AppImage runtime acquisition."""

load("//core:fetch.bzl", "fetch_pinned")
load(":pins.bzl", "RUNTIMES")

visibility(["//appimage/tests"])

HUB_NAME = "dx_appimage_tools"

def hub_build():
    """Returns the BUILD text of the runtime repository."""
    return "\n".join(['package(default_visibility = ["//visibility:public"])\n'] + [
        'filegroup(\n    name = "runtime_%s",\n    srcs = ["runtime-%s"],\n)\n' % (arch, arch)
        for arch in RUNTIMES
    ])

def _runtimes_impl(rctx):
    for arch, runtime in RUNTIMES.items():
        fetch_pinned(
            rctx,
            urls = runtime["urls"],
            download_as = "runtime-" + arch,
            sha256 = runtime["sha256"],
        )
    rctx.file("BUILD.bazel", hub_build())
    return rctx.repo_metadata(reproducible = True)

runtimes_repo = repository_rule(
    implementation = _runtimes_impl,
    doc = "Downloads the pinned type 2 runtimes.",
)

def _appimage_impl(mctx):
    runtimes_repo(name = HUB_NAME)
    return mctx.extension_metadata(reproducible = True)

appimage = module_extension(
    implementation = _appimage_impl,
    doc = "Declares the pinned AppImage runtime repository.",
)
