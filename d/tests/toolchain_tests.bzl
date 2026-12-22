"""D toolchain tests: what the generated LDC repositories get from their pins."""

load("//core:seven_zip.bzl", "decode_seven_zip")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//d/private/toolchain:archives.bzl", "decode_ldc", "ldc_build", "ldc_unused")
load("//d/private/toolchain:ldmd2.bzl", "ldmd2_descriptor")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS")
load("//d/private/toolchain:repos.bzl", "cross_build", "ldc_pin", "ldc_runtime")

def _triple_flags(cross):
    """Returns the -mtriple flags in the BUILD file of one cross cell."""
    return [part for part in cross_build(cross).split("\"") if part.startswith("-mtriple=")]

def _seven_zip_hosts(cell):
    """Returns the hosts the LDC rule of one cell gets a 7-Zip extractor for."""
    return sorted(decode_seven_zip(getattr(decode_ldc(ldc_pin(cell)), "seven_zip", "{}")).keys())

visibility("private")

def _checks():
    return [
        expect_equal("the LDC rule gets every cell's build from its pin", [name for name, cell in LDC_CELLS.items() if ldc_build(decode_ldc(ldc_pin(name))) != ldc_build(cell)], []),
        expect_equal("the LDC rule gets the closure each cell names", {name: [package.package for package in decode_ldc(ldc_pin(name)).runtime] for name in LDC_CELLS}, {name: [package.package for package in ldc_runtime(name)] for name in LDC_CELLS}),
        expect_equal("the LDC rule gets the windows arm64 addon", decode_ldc(ldc_pin("windows_arm64")).addon, LDC_CELLS["windows_arm64"].addon),
        expect_equal("only a cell with a .7z archive gets 7-Zip pins, and they cover its host", {name: name in _seven_zip_hosts(name) for name in LDC_CELLS}, {name: cell.archive.endswith(".7z") for name, cell in LDC_CELLS.items()}),
        expect_equal("an LDC repository drops the tools and libraries its BUILD file does not name", ldc_unused(LDC_CELLS["linux_x86_64"], [
            "bin/dub",
            "bin/ldc2",
            "bin/ldmd2",
            "bin/reggae",
            "lib/LLVMgold-ldc.so",
            "lib/libdruntime-ldc.a",
            "lib/libphobos2-ldc.a",
            "lib32/libphobos2-ldc.a",
        ]), ["bin/reggae", "lib/LLVMgold-ldc.so", "lib32/libphobos2-ldc.a"]),
        expect_equal("a windows arm64 LDC repository keeps the DLLs of its compiler and of its target", ldc_unused(LDC_CELLS["windows_arm64"], [
            "bin/ldc2.exe",
            "bin/libcurl.dll",
            "bin/rdmd.exe",
            "lib-windows-arm64/druntime-ldc-shared.dll",
            "lib-windows-arm64/druntime-ldc.lib",
            "lib/druntime-ldc-shared.dll",
            "lib/druntime-ldc.lib",
        ]), ["bin/rdmd.exe", "lib/druntime-ldc-shared.dll", "lib/druntime-ldc.lib"]),
        expect_equal("a cross compiler gets only its own triple", {name: _triple_flags(cross) for name, cross in LDC_CROSS_CELLS.items()}, {name: ["-mtriple=" + cross.triple] for name, cross in LDC_CROSS_CELLS.items()}),
        expect_equal("descriptor with closure", ldmd2_descriptor("k", "c"), "program=k\ncwd=-fdebug-prefix-map=\t=.\nenv_dir=LD_LIBRARY_PATH\tc\n"),
        expect_equal("descriptor without closure", ldmd2_descriptor("k", ""), "program=k\ncwd=-fdebug-prefix-map=\t=.\n"),
    ]

d_metadata_tests = load_tests(_checks)
