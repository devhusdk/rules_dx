"""Pinned LDC compiler and rules_d identities; the archive data is in pins.json."""

load("@dx_pins_data//:dx_d.bzl", "DATA")
load("//core/private:platform_constraints.bzl", "cell_constraints")

visibility(["//core/tests", "//d/private", "//d/private/lock", "//d/tests", "//tools/ci", "//tools/prebuilt"])

_PINS = DATA

_WINDOWS_ADDON = _PINS["archives"]["ldc_windows_addon"]

LDC_VERSION = _PINS["version"]

MSVC_ABI = "@llvm//constraints/windows/abi:msvc"

def _ldc_cell(cell, constraints = [], **fields):
    pin = _PINS["cells"][cell]
    return struct(
        archive = pin["urls"][0].rpartition("/")[2],
        exec_compatible_with = cell_constraints(cell) + constraints,
        sha256 = pin["sha256"],
        strip_prefix = pin["strip_prefix"],
        urls = pin["urls"],
        **fields,
    )

def _unix_cell(cell, linkopts, runtime, compiler_flags = []):
    return _ldc_cell(
        cell,
        addon = None,
        compiler = "bin/ldmd2",
        compiler_flags = compiler_flags,
        data_globs = [],
        druntime = "lib/libdruntime-ldc.a",
        dub = "bin/dub",
        ldc = "bin/ldc2",
        linkopts = ["-ldl", "-lm", "-lpthread"] + linkopts,
        phobos = "lib/libphobos2-ldc.a",
        runtime = runtime,
        runtime_deps = [],
    )

def _windows_cell(cell, lib, compiler_flags = [], data_globs = [], addon = None):
    return _ldc_cell(
        cell,
        constraints = [MSVC_ABI],
        addon = addon,
        compiler = "bin/ldmd2.exe",
        compiler_flags = ["-mscrtlib=msvcrt"] + compiler_flags,
        data_globs = ["bin/*.dll"] + data_globs,
        druntime = lib + "/druntime-ldc.lib",
        dub = "bin/dub.exe",
        ldc = "bin/ldc2.exe",
        linkopts = ["/NODEFAULTLIB:legacy_stdio_definitions.lib"],
        phobos = lib + "/phobos2-ldc.lib",
        runtime = [],
        runtime_deps = ["//d/private/toolchain:msvc_iso_stdio"],
    )

_LINUX_RUNTIME = ["gcc-12-base", "libgcc-s1", "zlib1g"]

_WINDOWS_ARM64_LIB = "lib-windows-arm64"

LDC_CELLS = {
    "linux_x86_64": _unix_cell("linux_x86_64", ["-lrt"], _LINUX_RUNTIME),
    "linux_arm64": _unix_cell("linux_arm64", ["-lrt"], _LINUX_RUNTIME),
    "macos_arm64": _unix_cell("macos_arm64", [], [], compiler_flags = ["-mtriple=arm64-apple-macosx{MACOS_MINIMUM_OS}"]),
    "windows_arm64": _windows_cell(
        "windows_arm64",
        _WINDOWS_ARM64_LIB,
        compiler_flags = ["-mtriple=aarch64-windows-msvc"],
        data_globs = [_WINDOWS_ARM64_LIB + "/*.dll"],
        addon = struct(
            keep = ["etc/ldc2.conf/55-target-windows-arm64.conf", _WINDOWS_ARM64_LIB],
            sha256 = _WINDOWS_ADDON["sha256"],
            urls = _WINDOWS_ADDON["urls"],
        ),
    ),
    "windows_x86_64": _windows_cell("windows_x86_64", "lib"),
}

LDC_RUNTIME_FILES = ["LICENSE"]

LDC_RUNTIME_GLOBS = ["etc/ldc2.conf/**", "import/**"]

LDC_RUNTIME_KEY = "-".join(sorted({cell.sha256: None for cell in LDC_CELLS.values()}) + [str(hash(str([
    LDC_RUNTIME_FILES,
    LDC_RUNTIME_GLOBS,
] + [(cell.compiler, cell.data_globs, cell.druntime, cell.dub, cell.phobos) for _, cell in sorted(LDC_CELLS.items())])))])

LDC_CROSS_CELLS = {
    "linux_arm64_to_linux_x86_64": struct(host = "linux_arm64", target = "linux_x86_64", triple = "x86_64-linux-gnu"),
    "linux_x86_64_to_linux_arm64": struct(host = "linux_x86_64", target = "linux_arm64", triple = "aarch64-linux-gnu"),
    "macos_arm64_to_linux_arm64": struct(host = "macos_arm64", target = "linux_arm64", triple = "aarch64-linux-gnu"),
    "windows_arm64_to_windows_x86_64": struct(host = "windows_arm64", target = "windows_x86_64", triple = "x86_64-windows-msvc"),
    "windows_x86_64_to_windows_arm64": struct(host = "windows_x86_64", target = "windows_arm64", triple = "aarch64-windows-msvc"),
}
