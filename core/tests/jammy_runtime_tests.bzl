"""Pinned Ubuntu 22.04 runtime package tests."""

load("@dx_pins_data//:dx_jammy.bzl", "DATA")
load("//core:jammy_runtime.bzl", "jammy_deb_urls", "jammy_packages")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS")
load("//erlang/private/toolchain:pins.bzl", erlang_cells = "CELLS")
load("//java/private/grpc:extensions.bzl", "CLOSURE_PACKAGES")
load("//typescript/private/playwright:closure.bzl", "BROWSER_PACKAGES", "browser_closure")

visibility("private")

_ARCHES = {"linux_arm64": "arm64", "linux_x86_64": "amd64"}

def _requested(cell):
    packages = erlang_cells[cell].runtime + jammy_packages(cell, LDC_CELLS[cell].runtime + CLOSURE_PACKAGES)
    for engine in BROWSER_PACKAGES:
        packages = packages + browser_closure(engine, cell)
    return sorted({package.package: None for package in packages})

def _checks():
    names = {cell: sorted(DATA["packages"][cell]) for cell in _ARCHES}
    return [
        expect_equal(
            "a deb comes from the dated snapshot, then launchpad",
            jammy_deb_urls("20260102T030405Z", "main/z/zlib", "zlib1g_1.2_arm64.deb"),
            [
                "https://snapshot.ubuntu.com/ubuntu/20260102T030405Z/pool/main/z/zlib/zlib1g_1.2_arm64.deb",
                "https://launchpad.net/ubuntu/+archive/primary/+files/zlib1g_1.2_arm64.deb",
            ],
        ),
        expect_equal("packages keep the asked order", [package.package for package in jammy_packages("linux_arm64", ["zlib1g", "libssl3"])], ["zlib1g", "libssl3"]),
        expect_equal("a cell without packages needs no pins", jammy_packages("macos_arm64", []), []),
    ] + [
        expect_equal(cell + " pins exactly the packages its users request", names[cell], _requested(cell))
        for cell in _ARCHES
    ] + [
        expect_equal(
            cell + " pins its own architecture",
            [package.deb for package in jammy_packages(cell, names[cell]) if not package.deb.endswith("_" + arch + ".deb")],
            [],
        )
        for cell, arch in _ARCHES.items()
    ]

jammy_runtime_tests = load_tests(_checks)
