"""MSVC toolchains over the windows_support repositories behind a license acceptance."""

load("//cc/private/toolchain:pins.bzl", "MSVC_TOOLSET_VERSION", "VC_REDIST_VERSION", "WINDOWS_SDK_INCLUDE_VERSION")
load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:license.bzl", "accepted", "unaccepted")
load(":layout.bzl", "SUPPORTED_CELLS")

HUB_NAME = "dx_msvc"
LICENSE = "visual-studio-build-tools"
LICENSE_URL = "https://visualstudio.microsoft.com/license-terms/"

UNACCEPTED = unaccepted("dx_msvc", "Visual Studio Build Tools license", LICENSE_URL, LICENSE)

def cell_name(host, target):
    """Returns the hub target name for a host and target architecture."""
    return "cc_toolchain_{}_{}".format(host, target)

def cell_files(vc_repo, sdk_repo, host, target):
    """Returns the labels of the msvc_runtime and windows_sdk files one cell needs."""
    vc = "@@{}//:".format(vc_repo)
    sdk = "@@{}//:".format(sdk_repo)
    return [
        vc + "msvc_include_files",
        vc + "msvc_lib_{}_files".format(target),
        vc + "msvc_host_tools",
    ] + [
        sdk + "winsdk_{}_include_files".format(d)
        for d in ["ucrt", "shared", "um", "winrt"]
    ] + [
        sdk + "winsdk_{}_lib_{}_files".format(d, target)
        for d in ["ucrt", "um"]
    ] + [sdk + "winsdk_bin_" + host]

def hub_build(accepted, vc_repo = "", sdk_repo = "", msvc_version = MSVC_TOOLSET_VERSION, sdk_version = WINDOWS_SDK_INCLUDE_VERSION, redist_version = VC_REDIST_VERSION):
    """Returns the BUILD text of the hub repository."""
    text = 'load("{}", "native_runtime")\n\npackage(default_visibility = ["//visibility:public"])\n\n'.format(str(Label("//deploy/private:native_runtime.bzl")))
    if accepted:
        text = 'load("{}", "msvc_cc_toolchain")\n'.format(str(Label(":toolchain.bzl"))) + text
    else:
        text = 'load("{}", "cc_toolchain_unavailable")\n\n'.format(str(Label("//cc/private/toolchain:unavailable.bzl"))) + text
    for host, target in SUPPORTED_CELLS:
        name = cell_name(host, target)
        if accepted:
            text += 'msvc_cc_toolchain(\n    name = "{}",\n    msvc_version = "{}",\n    sdk_version = "{}",\n    vc_repo = "{}",\n    sdk_repo = "{}",\n    files = {},\n    exec_cpu = "{}",\n    target_cpu = "{}",\n)\n\n'.format(
                name,
                msvc_version,
                sdk_version,
                vc_repo,
                sdk_repo,
                json.encode(cell_files(vc_repo, sdk_repo, host, target)),
                host,
                target,
            )
        else:
            text += 'cc_toolchain_unavailable(\n    name = "{}",\n    error = {},\n)\n\n'.format(name, json.encode(UNACCEPTED))
    for arch in ["x64", "arm64"]:
        files = ["@@{}//:vc_runtime_dlls_{}".format(vc_repo, arch)] if accepted else []
        text += 'filegroup(\n    name = "vcruntime_{}",\n    srcs = {},\n)\n\n'.format(arch, json.encode(files))
    text += render_config_settings({"windows_arm64": ["@platforms//os:windows", "@platforms//cpu:arm64"]}) + "\n\n"
    if accepted:
        text += 'native_runtime(\n    name = "msvc_vcruntime",\n    srcs = {},\n    notice = "{}",\n    redistribution = "app_local",\n    source = "Visual C++ Redistributable",\n    version = "{}",\n)\n\n'.format(
            render_select([(":windows_arm64", [":vcruntime_arm64"])], default = [":vcruntime_x64"]),
            str(Label("//cc/private/toolchain:msvc_vcruntime_notice")),
            redist_version,
        )
    else:
        text += 'cc_toolchain_unavailable(\n    name = "msvc_vcruntime",\n    error = {},\n)\n\n'.format(json.encode(UNACCEPTED))
    return text.rstrip("\n") + "\n"
