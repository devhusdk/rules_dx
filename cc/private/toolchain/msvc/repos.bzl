"""MSVC toolchains over the windows_support repositories behind a license acceptance."""

load("//cc/private/toolchain:pins.bzl", "MSVC_TOOLSET_VERSION", "VC_REDIST_VERSION", "WINDOWS_SDK_INCLUDE_VERSION")
load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:license.bzl", "accepted", "unaccepted")
load("//core:platform_key.bzl", "platform_constraints")
load(":layout.bzl", "SUPPORTED_CELLS")

visibility(["//cc/private/toolchain", "//cc/tests", "//tools/ci"])

HUB_NAME = "dx_msvc"
RUNTIME_NAME = "dx_msvc_runtime"
ASAN_NAME = "dx_msvc_asan"
SDK_NAME = "dx_windows_sdk"
LICENSE = "visual-studio-build-tools"
LICENSE_URL = "https://visualstudio.microsoft.com/license-terms/"

VCRUNTIME_NOTICE_FILE = "vcruntime_NOTICE.txt"

UNACCEPTED = unaccepted("dx_msvc", "Visual Studio Build Tools license", LICENSE_URL, LICENSE) + ". Every Windows workspace needs it, because rules_dx's check tools are built with MSVC; dx init --apply --accept-license " + LICENSE + " writes it"

RUNTIME_DIRECTORIES = [
    "msvc_com_libraries",
    "msvc_com_support_include",
    "msvc_common_libraries",
    "msvc_dynamic_debug_libraries",
    "msvc_dynamic_libraries",
    "msvc_include",
    "msvc_static_debug_libraries",
    "msvc_static_libraries",
    "msvc_vcruntime_include",
]

SDK_DIRECTORIES = [
    "winsdk_shared_include",
    "winsdk_ucrt_include",
    "winsdk_ucrt_lib",
    "winsdk_um_include",
    "winsdk_um_lib",
    "winsdk_winrt_include",
]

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

def vcruntime_notice():
    """Returns the notice shipped with the app-local Visual C++ Redistributable files."""
    return (
        "vcruntime140.dll, vcruntime140_1.dll, msvcp140.dll, msvcp140_1.dll and msvcp140_2.dll are the Microsoft Visual\n" +
        "C++ Redistributable files from the Visual Studio Build Tools. They are shipped\n" +
        "app-local under the distributable code terms of the Visual Studio license:\n" +
        LICENSE_URL + "\n\n" +
        "Copyright (c) Microsoft Corporation. All rights reserved.\n"
    )

def hub_build(accepted, vc_repo = "", sdk_repo = "", msvc_version = MSVC_TOOLSET_VERSION, sdk_version = WINDOWS_SDK_INCLUDE_VERSION, redist_version = VC_REDIST_VERSION):
    """Returns the BUILD text of the hub repository."""
    text = 'load("{}", "native_runtime")\n\npackage(default_visibility = ["//visibility:public"])\n\n'.format(str(Label("//deploy/private:native_runtime.bzl")))
    if accepted:
        text = 'load("{}", "msvc_cc_toolchain")\n'.format(str(Label(":toolchain.bzl"))) + text
    else:
        text = 'load("{}", "cc_toolchain_unavailable")\nload("{}", "msvc_unaccepted_directory")\n\n'.format(
            str(Label("//cc/private/toolchain:unavailable.bzl")),
            str(Label(":unaccepted.bzl")),
        ) + text
    for repo, names in [(vc_repo, RUNTIME_DIRECTORIES), (sdk_repo, SDK_DIRECTORIES)]:
        for name in names:
            if accepted:
                text += 'alias(\n    name = "{}",\n    actual = "@@{}//:{}",\n)\n\n'.format(name, repo, name)
            else:
                text += 'msvc_unaccepted_directory(\n    name = "{}",\n    error = {},\n)\n\n'.format(name, json.encode(UNACCEPTED))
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
    text += 'filegroup(\n    name = "msvc_host_tools",\n    srcs = {},\n)\n\n'.format(json.encode(["@@{}//:msvc_host_tools".format(vc_repo)] if accepted else []))
    for arch in ["x64", "arm64"]:
        files = ["@@{}//:vc_runtime_dlls_{}".format(vc_repo, arch)] if accepted else []
        text += 'filegroup(\n    name = "vcruntime_{}",\n    srcs = {},\n)\n\n'.format(arch, json.encode(files))
    text += render_config_settings({"windows_arm64": platform_constraints("windows_arm64")}) + "\n\n"
    if accepted:
        text += 'native_runtime(\n    name = "msvc_vcruntime",\n    srcs = {},\n    notice = "{}",\n    redistribution = "app_local",\n    source = "Visual C++ Redistributable",\n    version = "{}",\n)\n\n'.format(
            render_select([(":windows_arm64", [":vcruntime_arm64"])], default = [":vcruntime_x64"]),
            ":" + VCRUNTIME_NOTICE_FILE,
            redist_version,
        )
    else:
        text += 'cc_toolchain_unavailable(\n    name = "msvc_vcruntime",\n    error = {},\n)\n\n'.format(json.encode(UNACCEPTED))
    return text.rstrip("\n") + "\n"
