"""MSVC hub repository coverage."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")
load("@dx_windows_support//windows/private/extensions:msvc_runtime.bzl", "packages_with_exposed_files")
load("//cc/private/toolchain:unavailable.bzl", "cc_toolchain_unavailable")
load("//cc/private/toolchain/msvc:repos.bzl", "LICENSE_URL", "RUNTIME_DIRECTORIES", "SDK_DIRECTORIES", "UNACCEPTED", "VCRUNTIME_NOTICE_FILE", "cell_files", "hub_build", "vcruntime_notice")
load("//cc/private/toolchain/msvc:unaccepted.bzl", "msvc_unaccepted_directory")
load("//cc/private/toolchain/msvc:unavailable.bzl", "UNSUPPORTED")
load("//core:failure_test.bzl", "failure_test")
load("//core/testing:build_text.bzl", "build_targets")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "load_tests", "target_test")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

_VC = "windows_support++msvc_runtime+msvc_runtime"
_SDK = "windows_support++windows_sdk+windows_sdk"
_CELLS = ["x64_x64", "x64_arm64", "arm64_arm64", "arm64_x64"]

def _downloaded(names, architectures, host_tools):
    return packages_with_exposed_files({name: {} for name in names}, architectures, host_tools).keys()

_HOST_PACKAGES = [
    "Microsoft.VC.14.50.18.0.Tools.HostARM64.TargetX64.base",
    "Microsoft.VC.14.50.18.0.Tools.HostX64.TargetARM64.Res.base",
    "Microsoft.VC.14.50.18.0.Tools.HostX64.TargetX64.base",
]

_LIBRARY_PACKAGES = [
    "Microsoft.VC.14.50.18.0.CRT.ARM64.Desktop.base",
    "Microsoft.VC.14.50.18.0.CRT.Headers.base",
    "Microsoft.VC.14.50.18.0.CRT.Redist.X64.base",
    "Microsoft.VC.14.50.18.0.CRT.x64.Store.base",
]

_UNUSED_PACKAGES = [
    "Microsoft.VC.14.50.18.0.CRT.ARM64EC.Store.base",
    "Microsoft.VC.14.50.18.0.CRT.x64.OneCore.Desktop.base",
    "Microsoft.VC.14.50.18.0.CRT.x86.Desktop.base",
    "Microsoft.VC.14.50.18.0.Tools.HostX64.TargetX86.base",
    "Microsoft.VC.14.50.18.0.Tools.HostX86.TargetX64.base",
    "Microsoft.VisualCpp.CRT.Redist.X64",
]

def _named(targets, kind):
    return sorted([name for name, call in targets.items() if call.kind == kind])

def _checks():
    accepted = build_targets(hub_build(True, _VC, _SDK, "14.44.35207", "10.0.26100.0", "14.50.35710"))
    unaccepted = build_targets(hub_build(False))
    packages = _HOST_PACKAGES + _LIBRARY_PACKAGES + _UNUSED_PACKAGES
    return [
        expect_equal("packages of both hosts and targets", _downloaded(packages, ["x64", "arm64"], ["arm64", "x64"]), _HOST_PACKAGES + _LIBRARY_PACKAGES),
        expect_equal("packages without host tools", _downloaded(packages, ["x64", "arm64"], []), _LIBRARY_PACKAGES),
        expect_equal("packages of one host and target", _downloaded(packages, ["x64"], ["x64"]), [
            "Microsoft.VC.14.50.18.0.Tools.HostX64.TargetX64.base",
            "Microsoft.VC.14.50.18.0.CRT.Headers.base",
            "Microsoft.VC.14.50.18.0.CRT.Redist.X64.base",
            "Microsoft.VC.14.50.18.0.CRT.x64.Store.base",
        ]),
        expect_equal("cross cell files", cell_files(_VC, _SDK, "x64", "arm64"), [
            "@@" + _VC + "//:msvc_include_files",
            "@@" + _VC + "//:msvc_lib_arm64_files",
            "@@" + _VC + "//:msvc_host_tools",
            "@@" + _SDK + "//:winsdk_ucrt_include_files",
            "@@" + _SDK + "//:winsdk_shared_include_files",
            "@@" + _SDK + "//:winsdk_um_include_files",
            "@@" + _SDK + "//:winsdk_winrt_include_files",
            "@@" + _SDK + "//:winsdk_ucrt_lib_arm64_files",
            "@@" + _SDK + "//:winsdk_um_lib_arm64_files",
            "@@" + _SDK + "//:winsdk_bin_x64",
        ]),
        expect_equal(
            "unaccepted text",
            UNACCEPTED,
            "dx_msvc: the Visual Studio Build Tools license (https://visualstudio.microsoft.com/license-terms/) is not accepted; add dx_licenses.accept(ids = [\"visual-studio-build-tools\"]) to the root MODULE.bazel. Every Windows workspace needs it, because rules_dx's check tools are built with MSVC; dx init --apply --accept-license visual-studio-build-tools writes it",
        ),
        expect_contains("vcruntime notice carries the copyright line", vcruntime_notice(), "Copyright (c) Microsoft Corporation. All rights reserved."),
        expect_contains("vcruntime notice carries the license url", vcruntime_notice(), LICENSE_URL),
        expect_equal("accepted hub ships the vcruntime notice", accepted["msvc_vcruntime"].kwargs["notice"], ":" + VCRUNTIME_NOTICE_FILE),
    ] + [
        expect_equal(
            "cell %s_%s" % (host, target),
            [accepted["cc_toolchain_%s_%s" % (host, target)].kwargs[key] for key in ["msvc_version", "sdk_version", "vc_repo", "sdk_repo", "files", "exec_cpu", "target_cpu"]],
            ["14.44.35207", "10.0.26100.0", _VC, _SDK, cell_files(_VC, _SDK, host, target), host, target],
        )
        for host, target in [cell.split("_") for cell in _CELLS]
    ] + [
        expect_equal("accepted hub declares a toolchain per cell", _named(accepted, "msvc_cc_toolchain"), sorted(["cc_toolchain_" + cell for cell in _CELLS])),
        expect_equal("x64 runtime from msvc_runtime", accepted["vcruntime_x64"].kwargs["srcs"], ["@@" + _VC + "//:vc_runtime_dlls_x64"]),
        expect_equal("arm64 runtime from msvc_runtime", accepted["vcruntime_arm64"].kwargs["srcs"], ["@@" + _VC + "//:vc_runtime_dlls_arm64"]),
        expect_equal("accepted hub names the runtime version", accepted["msvc_vcruntime"].kwargs["version"], "14.50.35710"),
        expect_equal("accepted hub declares the runtime", accepted["msvc_vcruntime"].kind, "native_runtime"),
        expect_equal("accepted hub forwards a runtime directory", accepted["msvc_vcruntime_include"].kwargs["actual"], "@@" + _VC + "//:msvc_vcruntime_include"),
        expect_equal("accepted hub forwards an SDK directory", accepted["winsdk_um_lib"].kwargs["actual"], "@@" + _SDK + "//:winsdk_um_lib"),
        expect_equal("accepted hub forwards every directory", _named(accepted, "alias"), sorted(RUNTIME_DIRECTORIES + SDK_DIRECTORIES)),
        expect_equal("unaccepted hub makes every cell and the runtime unavailable", _named(unaccepted, "cc_toolchain_unavailable"), sorted(["cc_toolchain_" + cell for cell in _CELLS] + ["msvc_vcruntime"])),
        expect_equal("unaccepted hub stands in for every directory", _named(unaccepted, "msvc_unaccepted_directory"), sorted(RUNTIME_DIRECTORIES + SDK_DIRECTORIES)),
        expect_equal("every unaccepted target names the license", [call.kwargs["error"] for call in unaccepted.values() if "error" in call.kwargs], [UNACCEPTED] * (len(RUNTIME_DIRECTORIES) + len(SDK_DIRECTORIES) + len(_CELLS) + 1)),
        expect_equal("unaccepted hub ships no runtime", [unaccepted["vcruntime_" + arch].kwargs["srcs"] for arch in ["x64", "arm64"]], [[], []]),
        expect_equal("accepted hub forwards the host tools", accepted["msvc_host_tools"].kwargs["srcs"], ["@@" + _VC + "//:msvc_host_tools"]),
        expect_equal("unaccepted hub ships no host tools", unaccepted["msvc_host_tools"].kwargs["srcs"], []),
    ]

msvc_repos_tests = load_tests(_checks)

def msvc_unavailable_tests(name):
    """Declares the test that an unaccepted MSVC layout fails when used."""
    cc_toolchain_unavailable(
        name = name + "_target",
        error = UNACCEPTED,
        tags = ["manual"],
    )
    failure_test(
        name = name,
        target = ":" + name + "_target",
        expected_failure_substring = UNACCEPTED,
    )

def msvc_unsupported_tests(name):
    """Declares the test that the unsupported-platform guard fails when used."""
    cc_toolchain_unavailable(
        name = name + "_target",
        error = UNSUPPORTED,
        tags = ["manual"],
    )
    failure_test(
        name = name,
        target = ":" + name + "_target",
        expected_failure_substring = UNSUPPORTED,
    )

def _unaccepted_directory_impl(env, target):
    directory = target[DirectoryInfo]
    files = target[DefaultInfo].files.to_list()
    asserts.equals(env, 1, len(files))
    asserts.equals(env, files[0].dirname, directory.path)
    asserts.equals(env, files, directory.transitive_files.to_list())
    actions = actions_with_mnemonic(env, "DxLicenseUnaccepted")
    asserts.equals(env, 1, len(actions))
    action = actions[0]
    asserts.equals(env, files, action.outputs.to_list())
    asserts.true(env, action.argv[0].endswith("/cat") or action.argv[0].endswith("/cat.exe"), action.argv[0])
    writes = actions_with_mnemonic(env, "FileWrite")
    asserts.equals(env, [UNACCEPTED + "\n"], [a.content for a in writes])
    text = writes[0].outputs.to_list()
    asserts.true(env, text[0] in action.inputs.to_list(), action.inputs)
    asserts.equals(env, [f.path for f in text + files], action.argv[1:])

_unaccepted_directory_test = target_test(_unaccepted_directory_impl)

def msvc_unaccepted_directory_tests(name):
    """Declares the test that an unaccepted directory analyses and fails only in its own action."""
    msvc_unaccepted_directory(
        name = name + "_target",
        error = UNACCEPTED,
        tags = ["manual"],
    )
    _unaccepted_directory_test(
        name = name,
        size = "small",
        target_under_test = ":" + name + "_target",
    )
