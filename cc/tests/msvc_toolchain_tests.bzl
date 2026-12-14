"""Tests for the MSVC layout and the toolchain macro."""

load("@bazel_skylib//rules:diff_test.bzl", "diff_test")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//cc/private/toolchain:hub.bzl", "cc_hub_entries")
load("//cc/private/toolchain:pins.bzl", "MSVC_TOOLSET_VERSION", "VC_REDIST_VERSION", "WINDOWS_SDK_INCLUDE_VERSION")
load("//cc/private/toolchain/msvc:layout.bzl", "msvc_layout")
load("//cc/private/toolchain/msvc:subject.bzl", "msvc_toolchain_subject")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

_ROOT = "cc\\tests\\fixtures\\msvc_layout\\"
_VC = "sysroot\\Contents\\VC\\Tools\\MSVC\\14.44.35207\\"
_SDK = "sysroot\\base\\c\\"

def _expected(label, cpu, target_system, machine, tool_dir, bin_dirs, lib_arch):
    """Returns the observations for a toolchain subject."""
    sdk_include = _ROOT + _SDK + "Include\\10.0.26100.0\\"
    sdk_lib = _ROOT + "sysroot\\{}\\c\\".format(lib_arch)
    tool = "cc/tests/fixtures/msvc_layout/sysroot/Contents/VC/Tools/MSVC/14.44.35207/bin/" + tool_dir
    return "\n".join([
        "subject //cc/tests:" + label,
        "field cc.compiler=msvc-cl",
        "field cc.cpu=" + cpu,
        "field cc.family=msvc",
        "field cc.target_system=" + target_system,
        "field dll_link.has_dll_flag=True",
        "field env.INCLUDE=" + ";".join([_ROOT + _VC + "include", sdk_include + "ucrt", sdk_include + "shared", sdk_include + "um", sdk_include + "winrt"]),
        "field env.LIB=" + ";".join([_ROOT + _VC + "lib\\" + lib_arch, sdk_lib + "ucrt\\" + lib_arch, sdk_lib + "um\\" + lib_arch]),
        "field env.PATH=" + ";".join([_ROOT + d for d in bin_dirs]),
        "field env.TMP=",
        "field flags.brepro=c_compile cpp_compile archive exe_link dll_link",
        "field flags.c_conformance=none",
        "field flags.cpp_conformance=/Zc:__cplusplus /permissive-",
        "field flags.dbg=/MDd",
        "field flags.default=/MD",
        "field flags.machine=" + machine,
        "field flags.static_link_msvcrt=/MT",
        "field tool.archive=" + tool + "/lib.exe",
        "field tool.c_compile=" + tool + "/cl.exe",
        "field tool.cpp_compile=" + tool + "/cl.exe",
        "field tool.dll_link=" + tool + "/link.exe",
        "field tool.exe_link=" + tool + "/link.exe",
        "aspect_field aspect_seen=True",
        "aspect_field field_count=21",
        "aspect_field has_subject=True",
        "aspect_field subject_label=//cc/tests:" + label,
        "aspect_field transitive_count=0",
    ])

_VC_BIN = _VC + "bin\\"
_SDK_BIN = _SDK + "bin\\10.0.26100.0\\"

CELLS = [
    struct(
        name = "x64_x64",
        toolchain = "toolchain",
        expected = _expected("msvc_x64_x64_under_test", "x64_windows", "x86_64-pc-windows-msvc", "/MACHINE:X64", "Hostx64/x64", [_VC_BIN + "Hostx64\\x64", _SDK_BIN + "x64"], "x64"),
    ),
    struct(
        name = "x64_arm64",
        toolchain = "toolchain_x64_arm64",
        expected = _expected("msvc_x64_arm64_under_test", "arm64_windows", "aarch64-pc-windows-msvc", "/MACHINE:ARM64", "Hostx64/arm64", [_VC_BIN + "Hostx64\\arm64", _VC_BIN + "Hostx64\\x64", _SDK_BIN + "x64"], "arm64"),
    ),
    struct(
        name = "arm64_arm64",
        toolchain = "toolchain_arm64_arm64",
        expected = _expected("msvc_arm64_arm64_under_test", "arm64_windows", "aarch64-pc-windows-msvc", "/MACHINE:ARM64", "Hostarm64/arm64", [_VC_BIN + "Hostarm64\\arm64", _SDK_BIN + "arm64"], "arm64"),
    ),
    struct(
        name = "arm64_x64",
        toolchain = "toolchain_arm64_x64",
        expected = _expected("msvc_arm64_x64_under_test", "x64_windows", "x86_64-pc-windows-msvc", "/MACHINE:X64", "Hostarm64/x64", [_VC_BIN + "Hostarm64\\x64", _VC_BIN + "Hostarm64\\arm64", _SDK_BIN + "arm64"], "x64"),
    ),
]

def msvc_toolchain_tests(name):
    """Declares the layout and per-cell toolchain tests."""
    layout = msvc_layout("14.44.35207", "10.0.26100.0")
    vc = "sysroot/Contents/VC/Tools/MSVC/14.44.35207/"
    sdk = "sysroot/base/c/"
    bin_dir = vc + "bin/Hostx64/x64"
    starlark_test(
        name = name + "_layout",
        mode = "load",
        checks = [
            expect_equal("cl", layout.cl, bin_dir + "/cl.exe"),
            expect_equal("link", layout.link, bin_dir + "/link.exe"),
            expect_equal("lib", layout.lib, bin_dir + "/lib.exe"),
            expect_equal("ml", layout.ml, bin_dir + "/ml64.exe"),
            expect_equal("include dirs", layout.include_dirs, [
                vc + "include",
                sdk + "Include/10.0.26100.0/ucrt",
                sdk + "Include/10.0.26100.0/shared",
                sdk + "Include/10.0.26100.0/um",
                sdk + "Include/10.0.26100.0/winrt",
            ]),
            expect_equal("lib dirs", layout.lib_dirs, [
                vc + "lib/x64",
                "sysroot/x64/c/ucrt/x64",
                "sysroot/x64/c/um/x64",
            ]),
            expect_equal("bin dirs", layout.bin_dirs, [bin_dir, sdk + "bin/10.0.26100.0/x64"]),
            expect_equal(
                "repository roots",
                msvc_layout("14.44.35207", "10.0.26100.0", vc_root = "external/vc/", sdk_root = "external/sdk/").lib_dirs,
                ["external/vc/" + vc + "lib/x64", "external/sdk/sysroot/x64/c/ucrt/x64", "external/sdk/sysroot/x64/c/um/x64"],
            ),
        ],
    )
    cross = msvc_layout("14.44.35207", "10.0.26100.0", "x64", "arm64")
    native = msvc_layout("14.44.35207", "10.0.26100.0", "arm64", "arm64")
    arm64_to_x64 = msvc_layout("14.44.35207", "10.0.26100.0", "arm64", "x64")
    vc = "sysroot/Contents/VC/Tools/MSVC/14.44.35207/bin/"
    sdk_bin = "sysroot/base/c/bin/10.0.26100.0/"
    starlark_test(
        name = name + "_layout_arm64",
        mode = "load",
        checks = [
            expect_equal("cross cl", cross.cl, vc + "Hostx64/arm64/cl.exe"),
            expect_equal("cross ml", cross.ml, None),
            expect_equal("cross lib dirs", cross.lib_dirs[0], "sysroot/Contents/VC/Tools/MSVC/14.44.35207/lib/arm64"),
            expect_equal("cross bin dirs", cross.bin_dirs, [vc + "Hostx64/arm64", vc + "Hostx64/x64", sdk_bin + "x64"]),
            expect_equal("native cl", native.cl, vc + "Hostarm64/arm64/cl.exe"),
            expect_equal("native bin dirs", native.bin_dirs, [vc + "Hostarm64/arm64", sdk_bin + "arm64"]),
            expect_equal("arm64 to x64 cl", arm64_to_x64.cl, vc + "Hostarm64/x64/cl.exe"),
            expect_equal("arm64 to x64 ml", arm64_to_x64.ml, vc + "Hostarm64/x64/ml64.exe"),
            expect_equal("arm64 to x64 lib dirs", arm64_to_x64.lib_dirs[0], "sysroot/Contents/VC/Tools/MSVC/14.44.35207/lib/x64"),
            expect_equal("arm64 to x64 bin dirs", arm64_to_x64.bin_dirs, [vc + "Hostarm64/x64", vc + "Hostarm64/arm64", sdk_bin + "arm64"]),
        ],
    )
    x64 = "@platforms//cpu:x86_64"
    arm64 = "@platforms//cpu:arm64"
    starlark_test(
        name = name + "_toolchain_cells",
        mode = "load",
        checks = [
            expect_equal("cells", [(e.name, e.exec_compatible_with[1], e.target_compatible_with[1]) for e in cc_hub_entries() if e.name.startswith("msvc_windows_")], [
                ("msvc_windows_x86_64", x64, x64),
                ("msvc_windows_x86_64_to_arm64", x64, arm64),
                ("msvc_windows_arm64", arm64, arm64),
                ("msvc_windows_arm64_to_x86_64", arm64, x64),
            ]),
        ],
    )
    for cell in CELLS:
        subject = name + "_" + cell.name + "_under_test"
        msvc_toolchain_subject(
            name = subject,
            toolchain = "//cc/tests/fixtures/msvc_layout:" + cell.toolchain,
        )
        starlark_test(
            name = name + "_" + cell.name + "_toolchain",
            mode = "analysis",
            subjects = [":" + subject],
            expected_observations = cell.expected,
        )

def _versions_file(kind, values):
    return ['"""Resolved {} version information.'.format(kind), "", "Generated by windows_support; do not edit.", '"""', ""] + ["{} = {}".format(k, json.encode(v)) for k, v in values] + [""]

def msvc_version_tests(name):
    """Declares Windows tests that the pinned versions match the fetched msvc_runtime and windows_sdk."""
    windows = ["@platforms//os:windows"]
    write_file(
        name = name + "_msvc_runtime_expected",
        out = name + "_msvc_runtime_versions.bzl",
        content = _versions_file("MSVC runtime", [
            ("MSVC_TOOLSET_VERSION", MSVC_TOOLSET_VERSION),
            ("MSVC_COMPATIBILITY_VERSION", "19." + MSVC_TOOLSET_VERSION.removeprefix("14.")),
            ("VC_REDIST_VERSION", VC_REDIST_VERSION),
        ]),
        newline = "unix",
        target_compatible_with = windows,
    )
    diff_test(
        name = name + "_msvc_runtime",
        size = "small",
        file1 = ":" + name + "_msvc_runtime_expected",
        file2 = "@dx_msvc_runtime//:versions.bzl",
        target_compatible_with = windows,
    )
    write_file(
        name = name + "_windows_sdk_expected",
        out = name + "_windows_sdk_versions.bzl",
        content = _versions_file("Windows SDK", [
            ("WINDOWS_SDK_VERSION", "10.0.26100.7705"),
            ("WINDOWS_SDK_INCLUDE_VERSION", WINDOWS_SDK_INCLUDE_VERSION),
        ]),
        newline = "unix",
        target_compatible_with = windows,
    )
    diff_test(
        name = name + "_windows_sdk",
        size = "small",
        file1 = ":" + name + "_windows_sdk_expected",
        file2 = "@dx_windows_sdk//:versions.bzl",
        target_compatible_with = windows,
    )
