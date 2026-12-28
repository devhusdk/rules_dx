"""D toolchain tests: what the generated LDC repositories get from their pins."""

load("//core:seven_zip.bzl", "decode_seven_zip")
load("//core/testing:build_text.bzl", "build_targets")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//d/private/toolchain:archives.bzl", "decode_ldc", "ldc_bootstrap", "ldc_build", "ldc_unused")
load("//d/private/toolchain:ldmd2.bzl", "ldmd2_descriptor")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS", "LDC_CROSS_CELLS", "LDC_RUNTIME_KEY")
load("//d/private/toolchain:repos.bzl", "cross_build", "ldc_pin", "ldc_repository_name", "ldc_runtime", "ldc_runtime_archive")

def _cross_toolchain(cross):
    """Returns the attributes of the toolchain in the BUILD file of one cross cell."""
    return build_targets(cross_build(cross))["toolchain"].kwargs

def _cross_labels(name):
    """Returns the compilers, upstream's while ours is built and ours otherwise, and the runtime a cross cell called <host>_to_<target> must use."""
    host, _, target = name.partition("_to_")
    compilers = {
        str(Label("//d/private/settings:bootstrapping")): "@{}//:bootstrap_dmd".format(ldc_repository_name(host)),
        "//conditions:default": "@{}//:dmd".format(ldc_repository_name(host)),
    }
    return compilers, "@{}//:druntime".format(ldc_repository_name(target))

def _seven_zip_hosts(cell):
    """Returns the hosts the LDC rule of one cell gets a 7-Zip extractor for."""
    return sorted(decode_seven_zip(getattr(decode_ldc(ldc_pin(cell)), "seven_zip", "{}")).keys())

def _runtime_urls(key):
    """Returns the archive each cell takes from a prebuilt.json whose LDC runtime pins were built from key, or None."""
    prebuilt = {
        "tools": {"ldc_runtime": {
            "inputs_sha256": key,
            "release": "r",
            "sha256": {"linux_x86_64": "1" * 64, "windows_x86_64": "2" * 64},
        }},
        "urls": ["https://host/{release}/{asset}"],
    }
    archives = {cell: ldc_runtime_archive(prebuilt, cell) for cell in ["linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]}
    return {cell: archive.urls if archive else None for cell, archive in archives.items()}

def _bootstrap(release):
    """Returns the kind of the bootstrap_dmd target of a linux LDC repository that takes it from release, and the label it aliases."""
    target = build_targets(ldc_bootstrap(LDC_CELLS["linux_x86_64"], release))["bootstrap_dmd"]
    return (target.kind, target.kwargs.get("actual"))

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
        expect_equal("a cross compiler gets only its own triple", {name: [flag for flag in _cross_toolchain(cross)["compiler_flags"] if flag.startswith("-mtriple=")] for name, cross in LDC_CROSS_CELLS.items()}, {name: ["-mtriple=" + cross.triple] for name, cross in LDC_CROSS_CELLS.items()}),
        expect_equal("a cross cell runs its host's compiler and links its target's runtime", {name: (_cross_toolchain(cross)["d_compiler"].args[0], _cross_toolchain(cross)["druntime"]) for name, cross in LDC_CROSS_CELLS.items()}, {name: _cross_labels(name) for name in LDC_CROSS_CELLS}),
        expect_equal("a cell takes the prebuilt files of its own upstream release, and windows arm64 those of the release it shares", _runtime_urls(LDC_RUNTIME_KEY), {
            "linux_x86_64": ["https://host/r/dx-ldc-runtime-linux_x86_64.tar.gz"],
            "macos_arm64": None,
            "windows_arm64": ["https://host/r/dx-ldc-runtime-windows_x86_64.tar.gz"],
            "windows_x86_64": ["https://host/r/dx-ldc-runtime-windows_x86_64.tar.gz"],
        }),
        expect_equal("prebuilt files of another LDC release are not used", sorted({str(urls): None for urls in _runtime_urls("stale").values()}), ["None"]),
        expect_equal("a repository without upstream's compiler takes it from the whole release", _bootstrap("whole"), ("alias", "@whole//:bootstrap_dmd")),
        expect_equal("descriptor with closure", ldmd2_descriptor("k", "c"), "program=k\ncwd=-fdebug-prefix-map=\t=.\nenv_dir=LD_LIBRARY_PATH\tc\n"),
        expect_equal("descriptor without closure", ldmd2_descriptor("k", ""), "program=k\ncwd=-fdebug-prefix-map=\t=.\n"),
    ]

d_metadata_tests = load_tests(_checks)
