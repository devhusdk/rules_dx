"""MSVC hub repository coverage."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules/directory:providers.bzl", "DirectoryInfo")
load("@dx_windows_support//windows/private/extensions:msvc_runtime.bzl", "packages_with_exposed_files")
load("//cc/private/toolchain:unavailable.bzl", "cc_toolchain_unavailable")
load("//cc/private/toolchain/msvc:repos.bzl", "LICENSE_URL", "RUNTIME_DIRECTORIES", "SDK_DIRECTORIES", "UNACCEPTED", "VCRUNTIME_NOTICE_FILE", "cell_files", "hub_build", "vcruntime_notice")
load("//cc/private/toolchain/msvc:unaccepted.bzl", "msvc_unaccepted_directory")
load("//cc/private/toolchain/msvc:unavailable.bzl", "UNSUPPORTED")
load("//core:failure_test.bzl", "failure_test")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "expect_true", "load_tests", "target_test")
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

def _checks():
    accepted_hub = hub_build(True, _VC, _SDK, "14.44.35207", "10.0.26100.0", "14.50.35710")
    unaccepted_hub = hub_build(False)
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
            "dx_msvc: the Visual Studio Build Tools license (https://visualstudio.microsoft.com/license-terms/) is not accepted; add dx_licenses.accept(ids = [\"visual-studio-build-tools\"]) to the root MODULE.bazel",
        ),
        expect_contains("vcruntime notice carries the copyright line", vcruntime_notice(), "Copyright (c) Microsoft Corporation. All rights reserved."),
        expect_contains("vcruntime notice carries the license url", vcruntime_notice(), LICENSE_URL),
        expect_contains("accepted hub ships the vcruntime notice", accepted_hub, 'notice = ":' + VCRUNTIME_NOTICE_FILE + '"'),
        expect_contains("x64 cell", accepted_hub, 'name = "cc_toolchain_x64_x64",\n    msvc_version = "14.44.35207",\n    sdk_version = "10.0.26100.0",\n    vc_repo = "' + _VC + '",\n    sdk_repo = "' + _SDK + '",\n    files = ' + json.encode(cell_files(_VC, _SDK, "x64", "x64")) + ',\n    exec_cpu = "x64",\n    target_cpu = "x64",'),
        expect_contains("native arm64 cell", accepted_hub, "files = " + json.encode(cell_files(_VC, _SDK, "arm64", "arm64")) + ',\n    exec_cpu = "arm64",\n    target_cpu = "arm64",'),
        expect_contains("arm64 to x64 cell", accepted_hub, "files = " + json.encode(cell_files(_VC, _SDK, "arm64", "x64")) + ',\n    exec_cpu = "arm64",\n    target_cpu = "x64",'),
        expect_equal("one toolchain per cell", ['name = "cc_toolchain_%s",' % cell in accepted_hub for cell in _CELLS], [True] * len(_CELLS)),
        expect_true("accepted hub has no unavailable cell", "cc_toolchain_unavailable(" not in accepted_hub),
        expect_true("hub reads no repository at load time", "glob(" not in accepted_hub),
        expect_contains("x64 runtime from msvc_runtime", accepted_hub, 'name = "vcruntime_x64",\n    srcs = ["@@' + _VC + '//:vc_runtime_dlls_x64"],'),
        expect_contains("arm64 runtime from msvc_runtime", accepted_hub, 'name = "vcruntime_arm64",\n    srcs = ["@@' + _VC + '//:vc_runtime_dlls_arm64"],'),
        expect_contains("accepted hub names the runtime version", accepted_hub, 'version = "14.50.35710"'),
        expect_contains("accepted hub declares the runtime", accepted_hub, 'name = "msvc_vcruntime"'),
        expect_contains("accepted hub forwards a runtime directory", accepted_hub, 'alias(\n    name = "msvc_vcruntime_include",\n    actual = "@@' + _VC + '//:msvc_vcruntime_include",\n)'),
        expect_contains("accepted hub forwards an SDK directory", accepted_hub, 'alias(\n    name = "winsdk_um_lib",\n    actual = "@@' + _SDK + '//:winsdk_um_lib",\n)'),
        expect_equal("accepted hub forwards every directory", accepted_hub.count("alias(\n"), len(RUNTIME_DIRECTORIES) + len(SDK_DIRECTORIES)),
        expect_true("accepted hub has no unaccepted directory", "msvc_unaccepted_directory(" not in accepted_hub),
        expect_equal("unaccepted hub makes every cell and the runtime unavailable", ['cc_toolchain_unavailable(\n    name = "%s"' % name in unaccepted_hub for name in ["cc_toolchain_" + cell for cell in _CELLS] + ["msvc_vcruntime"]], [True] * (len(_CELLS) + 1)),
        expect_equal("unaccepted hub stands in for every directory", unaccepted_hub.count("msvc_unaccepted_directory(\n"), len(RUNTIME_DIRECTORIES) + len(SDK_DIRECTORIES)),
        expect_equal("every unaccepted target names the license", unaccepted_hub.count("error = " + json.encode(UNACCEPTED)), unaccepted_hub.count("cc_toolchain_unavailable(\n") + unaccepted_hub.count("msvc_unaccepted_directory(\n")),
        expect_true("unaccepted hub forwards no directory", "alias(" not in unaccepted_hub),
        expect_contains("unaccepted hub ships no runtime", unaccepted_hub, 'name = "vcruntime_arm64",\n    srcs = [],'),
        expect_contains("accepted hub forwards the host tools", accepted_hub, 'name = "msvc_host_tools",\n    srcs = ["@@' + _VC + '//:msvc_host_tools"],'),
        expect_contains("unaccepted hub ships no host tools", unaccepted_hub, 'name = "msvc_host_tools",\n    srcs = [],'),
        expect_true("unaccepted hub builds no toolchain", "msvc_cc_toolchain(" not in unaccepted_hub),
        expect_true("unaccepted hub names no payload repository", "msvc_runtime" not in unaccepted_hub and "windows_sdk" not in unaccepted_hub),
        expect_true("unaccepted hub declares no runtime", "native_runtime(" not in unaccepted_hub),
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
