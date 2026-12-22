"""D toolchain pin and acquisition tests."""

load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "expect_true", "starlark_test")
load("//d/private/toolchain:archives.bzl", "decode_ldc", "ldc_build", "ldc_required_paths")
load("//d/private/toolchain:ldmd2.bzl", "ldmd2_descriptor")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS", "LDC_VERSION")
load("//d/private/toolchain:repos.bzl", "ldc_pin", "ldc_runtime")

def _checks():
    linux = LDC_CELLS["linux_x86_64"]
    windows = [LDC_CELLS["windows_x86_64"], LDC_CELLS["windows_arm64"]]
    return [
        expect_true("every prefix names the version", all([LDC_VERSION in cell.strip_prefix for cell in LDC_CELLS.values()])),
        expect_true("macos has no librt", "-lrt" not in LDC_CELLS["macos_arm64"].linkopts),
        expect_equal("macos has no runtime closure", ldc_runtime("macos_arm64"), []),
        expect_equal("the LDC rule gets every cell's build from its pin", [name for name, cell in LDC_CELLS.items() if ldc_build(decode_ldc(ldc_pin(name))) != ldc_build(cell)], []),
        expect_equal("the LDC rule gets the closure each cell names", {name: [package.package for package in decode_ldc(ldc_pin(name)).runtime] for name in LDC_CELLS}, {name: [package.package for package in ldc_runtime(name)] for name in LDC_CELLS}),
        expect_equal("the LDC rule gets the windows arm64 addon", decode_ldc(ldc_pin("windows_arm64")).addon, LDC_CELLS["windows_arm64"].addon),
        expect_true("acquisition requires the real compiler", "bin/ldc2" in ldc_required_paths(linux)),
        expect_true("windows archives are 7z", all([cell.archive.endswith(".7z") for cell in windows])),
        expect_true("windows cells use the msvc abi", all([("@llvm//constraints/windows/abi:msvc" in cell.exec_compatible_with) for cell in windows])),
        expect_true("only windows arm64 has the addon", LDC_CELLS["windows_arm64"].addon != None and LDC_CELLS["windows_x86_64"].addon == None and linux.addon == None),
        expect_contains("windows arm64 targets arm64", LDC_CELLS["windows_arm64"].compiler_flags, "-mtriple=aarch64-windows-msvc"),
        expect_true("windows has no launcher", not any([cell.wrapper for cell in windows]) and linux.wrapper),
        expect_equal("linux has no runtime deps", linux.runtime_deps, []),
        expect_contains("windows refuses legacy stdio", LDC_CELLS["windows_x86_64"].linkopts, "/NODEFAULTLIB:legacy_stdio_definitions.lib"),
        expect_equal("descriptor with closure", ldmd2_descriptor("k", "c"), "program=k\ncwd=-fdebug-prefix-map=\t=.\nenv_dir=LD_LIBRARY_PATH\tc\n"),
        expect_equal("descriptor without closure", ldmd2_descriptor("k", ""), "program=k\ncwd=-fdebug-prefix-map=\t=.\n"),
    ]

def d_metadata_tests(name, size):
    """Declares the D toolchain metadata test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _checks(),
    )
