"""Pinned GHC bindist and native closure identities; the archive data is in pins.json."""

load("@dx_pins_data//:dx_haskell.bzl", "DATA")
load("//core/modules:platforms.bzl", "EMULATED_BY")
load("//core/private:platform_constraints.bzl", "cell_constraints")

visibility(["//core/tests", "//haskell", "//haskell/lib", "//haskell/private", "//haskell/tests"])

_PINS = DATA

GHC_VERSION = _PINS["version"]

def _archive(name):
    pin = _PINS["archives"][name]
    return struct(sha256 = pin["sha256"], strip_prefix = pin.get("strip_prefix", ""), urls = pin["urls"])

_BOOT_PACKAGES = _PINS["boot_packages"]

def _deb(package, cell):
    return _PINS["archives"]["deb__%s__%s" % (package, cell)]

def _windows_cell(host):
    return struct(
        blocker = "",
        exe_suffix = ".exe",
        boot_packages = _BOOT_PACKAGES["windows"],
        ghc_libdir_triple = "x86_64-windows",
        host = host,
        deb_arch = "",
        locale = "C",
        exec_compatible_with = cell_constraints(host),
        ghc = _archive("ghc__windows_x86_64"),
        cabal = _archive("cabal__windows_x86_64"),
        runtime = [],
        gmp_license = True,
        mingw_cc = True,
    )

CELLS = {
    "linux_x86_64": struct(
        blocker = "",
        exe_suffix = "",
        boot_packages = _BOOT_PACKAGES["posix"],
        ghc_libdir_triple = "x86_64-linux",
        host = "linux_x86_64",
        deb_arch = "amd64",
        locale = "C",
        exec_compatible_with = cell_constraints("linux_x86_64"),
        ghc = _archive("ghc__linux_x86_64"),
        cabal = _archive("cabal__linux_x86_64"),
        runtime = [
            struct(
                copyright = "usr/share/doc/libgmp10/copyright",
                deb = _deb("libgmp10", "linux_x86_64")["urls"][-1],
                libraries = {"libgmp.so.10": "usr/lib/x86_64-linux-gnu/libgmp.so.10"},
                license = "LGPL-3.0-or-later OR GPL-2.0-or-later",
                package = "libgmp10",
                sha256 = _deb("libgmp10", "linux_x86_64")["sha256"],
                urls = _deb("libgmp10", "linux_x86_64")["urls"],
            ),
            struct(
                copyright = "usr/share/doc/libtinfo6/copyright",
                deb = _deb("libtinfo6", "linux_x86_64")["urls"][-1],
                libraries = {"libtinfo.so.6": "lib/x86_64-linux-gnu/libtinfo.so.6"},
                license = "X11",
                package = "libtinfo6",
                sha256 = _deb("libtinfo6", "linux_x86_64")["sha256"],
                urls = _deb("libtinfo6", "linux_x86_64")["urls"],
            ),
        ],
    ),
    "linux_arm64": struct(
        blocker = "",
        exe_suffix = "",
        boot_packages = _BOOT_PACKAGES["posix"],
        ghc_libdir_triple = "aarch64-linux",
        host = "linux_arm64",
        deb_arch = "arm64",
        locale = "C",
        exec_compatible_with = cell_constraints("linux_aarch64"),
        ghc = _archive("ghc__linux_arm64"),
        cabal = _archive("cabal__linux_arm64"),
        runtime = [
            struct(
                copyright = "usr/share/doc/libgmp10/copyright",
                deb = _deb("libgmp10", "linux_arm64")["urls"][-1],
                libraries = {"libgmp.so.10": "usr/lib/aarch64-linux-gnu/libgmp.so.10"},
                license = "LGPL-3.0-or-later OR GPL-2.0-or-later",
                package = "libgmp10",
                sha256 = _deb("libgmp10", "linux_arm64")["sha256"],
                urls = _deb("libgmp10", "linux_arm64")["urls"],
            ),
            struct(
                copyright = "usr/share/doc/libtinfo6/copyright",
                deb = _deb("libtinfo6", "linux_arm64")["urls"][-1],
                libraries = {"libtinfo.so.6": "lib/aarch64-linux-gnu/libtinfo.so.6"},
                license = "X11",
                package = "libtinfo6",
                sha256 = _deb("libtinfo6", "linux_arm64")["sha256"],
                urls = _deb("libtinfo6", "linux_arm64")["urls"],
            ),
        ],
    ),
    "macos_arm64": struct(
        blocker = "",
        exe_suffix = "",
        boot_packages = _BOOT_PACKAGES["posix"],
        ghc_libdir_triple = "aarch64-osx",
        host = "macos_arm64",
        deb_arch = "",
        locale = "C",
        exec_compatible_with = cell_constraints("macos_aarch64"),
        ghc = _archive("ghc__macos_arm64"),
        cabal = _archive("cabal__macos_arm64"),
        runtime = [],
        gmp_license = True,
    ),
    "windows_arm64": _windows_cell("windows_arm64"),
    "windows_x86_64": _windows_cell("windows_x86_64"),
}

def qualified_cells(cells = CELLS):
    """Returns the cells that are not blocked."""
    return [cell for cell in sorted(cells.keys()) if cells[cell].blocker == ""]

def ghc_libraries():
    """Returns the sorted names of the libraries that the GHC of any cell ships."""
    return sorted({name: None for cell in ALL_CELLS.values() for name in cell.boot_packages})

def lock_platforms():
    """Returns the target triple and the boot packages of the GHC of each cell, for which a cabal lock is solved."""
    return {
        cell: {
            "packages": CELLS[cell].boot_packages,
            "triple": CELLS[cell].ghc.strip_prefix.removeprefix("ghc-{}-".format(GHC_VERSION)),
        }
        for cell in qualified_cells()
        if cell not in EMULATED_BY
    }

def lock_ghc():
    """Returns the JSON of the GHC facts a cabal lock depends on."""
    return json.encode({"platforms": lock_platforms(), "version": GHC_VERSION})

def _apk(package, cell, license, libraries):
    pin = _PINS["archives"]["apk__%s__%s" % (package, cell)]
    return struct(package = package, url = pin["urls"][0], sha256 = pin["sha256"], license = license, libraries = libraries)

def _musl_cell(cell, glibc, arch):
    loader = "ld-musl-%s.so.1" % arch
    return struct(
        blocker = "",
        exe_suffix = "",
        boot_packages = glibc.boot_packages,
        ghc_libdir_triple = glibc.ghc_libdir_triple,
        host = glibc.host,
        deb_arch = "",
        locale = "C",
        exec_compatible_with = glibc.exec_compatible_with,
        target_compatible_with = glibc.exec_compatible_with + [str(Label("@llvm//constraints/libc:musl"))],
        ghc = _archive("ghc__" + cell),
        cabal = glibc.cabal,
        runtime = [],
        loader = loader,
        apks = [
            _apk("musl", cell, license = "MIT", libraries = {loader: "lib/" + loader}),
            _apk("libffi", cell, license = "MIT", libraries = {"libffi.so.8": "usr/lib/libffi.so.8.1.2"}),
            _apk("libncursesw", cell, license = "X11", libraries = {"libncursesw.so.6": "usr/lib/libncursesw.so.6.4"}),
            _apk("gmp", cell, license = "LGPL-3.0-or-later OR GPL-2.0-or-later", libraries = {"libgmp.so.10": "usr/lib/libgmp.so.10.4.1"}),
            _apk("gmp-dev", cell, license = "LGPL-3.0-or-later OR GPL-2.0-or-later", libraries = {"libgmp.a": "usr/lib/libgmp.a"}),
            _apk("libstdc++", cell, license = "GPL-3.0-or-later WITH GCC-exception-3.1", libraries = {"libstdc++.so.6": "usr/lib/libstdc++.so.6.0.30"}),
            _apk("libgcc", cell, license = "GPL-3.0-or-later WITH GCC-exception-3.1", libraries = {"libgcc_s.so.1": "usr/lib/libgcc_s.so.1"}),
        ],
        loader_aliases = {
            "libc.musl-%s.so.1" % arch: loader,
            "libc.so": loader,
            "libdl.so": loader,
            "libm.so": loader,
            "libpthread.so": loader,
            "librt.so": loader,
            "libffi.so": "libffi.so.8",
            "libgmp.so": "libgmp.so.10",
            "libstdc++.so": "libstdc++.so.6",
        },
        gmp_license = True,
    )

MUSL_CELLS = {
    "linux_arm64_musl": _musl_cell("linux_arm64_musl", CELLS["linux_arm64"], "aarch64"),
    "linux_x86_64_musl": _musl_cell("linux_x86_64_musl", CELLS["linux_x86_64"], "x86_64"),
}

ALL_CELLS = CELLS | MUSL_CELLS

CROSS_CELLS = {
    "linux_arm64_to_linux_x86_64": struct(host = "linux_arm64", target = "linux_x86_64", cc_target = "x86_64-linux-gnu", llvm_backend = False),
    "linux_x86_64_to_linux_arm64": struct(host = "linux_x86_64", target = "linux_arm64", cc_target = "aarch64-linux-gnu", llvm_backend = False),
    "macos_arm64_to_linux_arm64": struct(host = "macos_arm64", target = "linux_arm64", cc_target = "aarch64-linux-gnu", llvm_backend = True),
}
