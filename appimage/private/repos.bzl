"""Hermetic AppImage tool acquisition."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:host.bzl", "host_cell_of")
load(":pins.bzl", "ARCHES", "RUNTIMES", "TOOLS", "TOOL_BINARIES")

visibility(["//appimage", "//appimage/tests"])

HUB_NAME = "dx_appimage_tools"

_BUILD = """package(default_visibility = ["//visibility:public"])

filegroup(
    name = "tools",
    srcs = [%s],
)

filegroup(
    name = "runtime_x86_64",
    srcs = ["runtime-x86_64"],
)

filegroup(
    name = "runtime_aarch64",
    srcs = ["runtime-aarch64"],
)
"""

_UNSUPPORTED_BUILD = """package(default_visibility = ["//visibility:public"])

[filegroup(
    name = name,
    target_compatible_with = ["@platforms//:incompatible", "%s"],
) for name in ["tools", "runtime_x86_64", "runtime_aarch64"]]
"""

def unsupported_build():
    """Returns the BUILD text of the tool repository on a host without pinned tools."""
    return _UNSUPPORTED_BUILD % Label("//core/platforms:appimage_unsupported")

def hub_build():
    """Returns the BUILD text of the tool repository."""
    names = ", ".join(['"bin/' + name + '"' for name in TOOL_BINARIES])
    return _BUILD % names

def host_arch(cell):
    """Returns the pinned arch name of a host cell, or an empty string."""
    return {"linux_arm64": "aarch64", "linux_x86_64": "x86_64"}.get(cell, "")

def host_error(cell):
    """Returns why a host cell cannot acquire the tools, or an empty string."""
    if not host_arch(cell):
        return "AppImage tools are only pinned for linux_x86_64 and linux_arm64, not " + cell
    return ""

def tools_build(os_name, arch):
    """Returns the BUILD text of the tool repository for a host os name and arch."""
    return unsupported_build() if host_error(host_cell_of(os_name, arch)) else hub_build()

def _tools_impl(rctx):
    cell = host_cell_of(rctx.attr.os, rctx.attr.arch)
    if host_error(cell):
        rctx.file("BUILD.bazel", unsupported_build())
        return rctx.repo_metadata(reproducible = True)
    tool = TOOLS[host_arch(cell)]
    fetch_pinned(
        rctx,
        urls = [tool["url"]],
        download_as = "appimagetool.AppImage",
        sha256 = tool["sha256"],
        executable = True,
    )
    for arch in ARCHES:
        fetch_pinned(
            rctx,
            urls = [RUNTIMES[arch]["url"]],
            download_as = "runtime-" + arch,
            sha256 = RUNTIMES[arch]["sha256"],
            executable = True,
        )
    rctx.file("extract/.keep", "")
    result = rctx.execute(
        [rctx.path("appimagetool.AppImage"), "--appimage-extract"],
        working_directory = "extract",
    )
    if result.return_code != 0:
        fail("rules_dx: extracting the appimagetool image failed: " + result.stderr)
    for name in TOOL_BINARIES:
        rctx.symlink("extract/squashfs-root/usr/bin/" + name, "bin/" + name)
    rctx.delete("appimagetool.AppImage")
    rctx.file("BUILD.bazel", tools_build(rctx.attr.os, rctx.attr.arch))
    return rctx.repo_metadata(reproducible = True)

tools_repo = repository_rule(
    implementation = _tools_impl,
    attrs = {
        "arch": attr.string(mandatory = True, doc = "Host cpu name, as `module_ctx.os.arch` reports it."),
        "os": attr.string(mandatory = True, doc = "Host os name, as `module_ctx.os.name` reports it."),
    },
    doc = "Downloads the pinned appimagetool and the type 2 runtimes.",
)
