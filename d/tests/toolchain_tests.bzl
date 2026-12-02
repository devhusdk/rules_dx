"""D toolchain pin and acquisition tests."""

load("//core/private:pins_data.bzl", "ARCHIVES")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "expect_true", "starlark_test")
load("//d/private/toolchain:ldmd2.bzl", "ldmd2_descriptor")
load("//d/private/toolchain:pins.bzl", "CONTAINERS_VERSION", "DCD_VERSION", "INIFILED_VERSION", "LDC_CELLS", "LDC_CROSS_CELLS", "LDC_VERSION", "LIBDDOC_VERSION", "LIBDPARSE_VERSION", "RULES_D_VERSION")
load("//d/private/toolchain:repos.bzl", "ldc_required_paths", "ldc_runtime")

def _checks():
    linux = LDC_CELLS["linux_x86_64"]
    windows = [LDC_CELLS["windows_x86_64"], LDC_CELLS["windows_arm64"]]
    return [
        expect_equal("cross cells", sorted(LDC_CROSS_CELLS.keys()), ["linux_arm64_to_linux_x86_64", "linux_x86_64_to_linux_arm64", "macos_arm64_to_linux_arm64", "windows_arm64_to_windows_x86_64", "windows_x86_64_to_windows_arm64"]),
        expect_equal("rules_d version", RULES_D_VERSION, "0.13.1"),
        expect_equal("ldc version", LDC_VERSION, "1.43.0"),
        expect_equal("pinned cells", sorted(LDC_CELLS.keys()), ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]),
        expect_equal("arm64 linux archive", LDC_CELLS["linux_arm64"].archive, "ldc2-1.43.0-linux-aarch64.tar.xz"),
        expect_equal("macos archive", LDC_CELLS["macos_arm64"].archive, "ldc2-1.43.0-osx-arm64.tar.xz"),
        expect_true("every prefix names the version", all([LDC_VERSION in cell.strip_prefix for cell in LDC_CELLS.values()])),
        expect_equal("linux arm64 constraints", LDC_CELLS["linux_arm64"].exec_compatible_with, ["@platforms//os:linux", "@platforms//cpu:aarch64"]),
        expect_equal("macos constraints", LDC_CELLS["macos_arm64"].exec_compatible_with, ["@platforms//os:macos", "@platforms//cpu:aarch64"]),
        expect_true("macos has no librt", "-lrt" not in LDC_CELLS["macos_arm64"].linkopts),
        expect_equal("macos has no runtime closure", ldc_runtime("macos_arm64"), []),
        expect_equal("linux arm64 runtime closure", sorted([package.package for package in ldc_runtime("linux_arm64")]), ["gcc-12-base", "libgcc-s1", "zlib1g"]),
        expect_equal("linux archive", linux.archive, "ldc2-1.43.0-linux-x86_64.tar.xz"),
        expect_contains("linux prefix names the version", linux.strip_prefix, LDC_VERSION),
        expect_equal("linux runtime closure", sorted([package.package for package in ldc_runtime("linux_x86_64")]), ["gcc-12-base", "libgcc-s1", "zlib1g"]),
        expect_true("acquisition requires the real compiler", "bin/ldc2" in ldc_required_paths(linux)),
        expect_equal("windows required paths", ldc_required_paths(LDC_CELLS["windows_x86_64"]), ["bin/ldc2.exe", "bin/ldmd2.exe", "etc/ldc2.conf", "lib/druntime-ldc.lib", "lib/phobos2-ldc.lib"]),
        expect_equal("windows arm64 required paths", ldc_required_paths(LDC_CELLS["windows_arm64"])[3:], ["lib-windows-arm64/druntime-ldc.lib", "lib-windows-arm64/phobos2-ldc.lib"]),
        expect_true("windows archives are 7z", all([cell.archive.endswith(".7z") for cell in windows])),
        expect_true("windows cells use the msvc abi", all([("@llvm//constraints/windows/abi:msvc" in cell.exec_compatible_with) for cell in windows])),
        expect_true("only windows arm64 has the addon", LDC_CELLS["windows_arm64"].addon != None and LDC_CELLS["windows_x86_64"].addon == None and linux.addon == None),
        expect_contains("windows arm64 targets arm64", LDC_CELLS["windows_arm64"].compiler_flags, "-mtriple=aarch64-windows-msvc"),
        expect_true("windows has no launcher", not any([cell.wrapper for cell in windows]) and linux.wrapper),
        expect_equal("linux has no runtime deps", linux.runtime_deps, []),
        expect_contains("windows refuses legacy stdio", LDC_CELLS["windows_x86_64"].linkopts, "/NODEFAULTLIB:legacy_stdio_definitions.lib"),
        expect_equal("descriptor with closure", ldmd2_descriptor("k", "c"), "program=k\ncwd=-fdebug-prefix-map=\t=.\nenv_dir=LD_LIBRARY_PATH\tc\n"),
        expect_equal("descriptor without closure", ldmd2_descriptor("k", ""), "program=k\ncwd=-fdebug-prefix-map=\t=.\n"),
        expect_equal("libdparse version", LIBDPARSE_VERSION, "0.25.1"),
        expect_equal("tool sources", sorted([name for name in ARCHIVES if name.startswith("dx_d_")]), ["dx_d_containers", "dx_d_dcd", "dx_d_dscanner", "dx_d_inifiled", "dx_d_libddoc", "dx_d_libdparse"]),
        expect_equal("dcd version", DCD_VERSION, "0.19.4"),
        expect_equal("containers version", CONTAINERS_VERSION, "0.9.0"),
        expect_equal("inifiled version", INIFILED_VERSION, "2.0.0"),
        expect_equal("libddoc version", LIBDDOC_VERSION, "0.8.0"),
        expect_equal("one libdparse source", len([name for name in ARCHIVES if "libdparse" in name]), 1),
    ]

def d_metadata_tests(name, size):
    """Declares the D toolchain metadata test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _checks(),
    )
