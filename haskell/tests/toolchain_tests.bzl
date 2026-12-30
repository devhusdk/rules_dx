"""Haskell toolchain pin and settings tests."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts", "unittest")
load("@rules_cc//cc:find_cc_toolchain.bzl", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("//core:cells.bzl", "unsupported")
load("//core:platform_key.bzl", "strip_exe")
load("//core/modules:platforms.bzl", "GLIBC_FLOOR")
load("//core/testing:build_text.bzl", "build_strings", "build_targets")
load("//core/testing:defs.bzl", "expect_equal", "expect_false", "expect_true", "load_tests")
load("//haskell/private/toolchain:cell_deps.bzl", "package_deps", "package_flags", "tool_labels")
load("//haskell/private/toolchain:hub.bzl", "alias_repository", "hub_files")
load("//haskell/private/toolchain:lock.bzl", "pin_problems")
load("//haskell/private/toolchain:package_db.bzl", "bindist_path", "boot_packages", "glob_matches", "hs_library_patterns", "package_conf", "package_dirs", "package_imports")
load("//haskell/private/toolchain:packages.bzl", "cabal_libraries", "components", "is_sha256", "package_build", "render_labels")
load("//haskell/private/toolchain:pins.bzl", "ALL_CELLS", "CELLS", "GHC_VERSION", "MUSL_CELLS", "lock_platforms", "qualified_cells")
load("//haskell/private/toolchain:repos.bzl", "CLOSURE_DIR", "LIBDIR", "MUSL_TOOL_ARGS", "NO_HOST_TOOL", "cell_matches_host", "cell_pin", "closure_library_dirs", "cross_libdir_moves", "decode_cell", "drop_host_sdk_dirs", "dropped_import_libs", "ghc_flag_attrs", "ghc_library_dir_name", "ghc_settings", "host_cxx_library_dirs", "host_path", "links_extra_libraries", "llvm_cxx_library", "llvm_toolchain_attrs", "musl_argv", "musl_config", "profiling_aliases", "runtime_urls", "stub_build", "toolchain_libraries", "unused_profiling_files")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic", "single_action")

visibility(["//haskell/tests/fixtures/runtime"])

_SETTINGS = """[("C compiler command", "/usr/bin/gcc")
,("C compiler flags", "--target=x86_64-linux-gnu")
,("C++ compiler command", "/usr/bin/g++")
,("C++ compiler flags", "--target=x86_64-linux-gnu")
,("C compiler link flags", "--target=x86_64-linux-gnu -fuse-ld=gold")
,("CPP command", "/usr/bin/gcc")
,("Haskell CPP command", "/usr/bin/gcc")
,("JavaScript CPP command", "/usr/bin/gcc")
,("C-- CPP command", "/usr/bin/gcc")
,("Merge objects command", "/usr/bin/ld.gold")
,("ar command", "/usr/bin/ar")
,("ranlib command", "/usr/bin/ranlib")
,("otool command", "otool")
,("install_name_tool command", "install_name_tool")
,("windres command", "/bin/false")
,("LLVM llc command", "llc")
,("LLVM opt command", "opt")
,("LLVM llvm-as command", "clang")
,("unlit command", "$topdir/../bin/unlit")
]"""

_CONF = """name: ghc-bignum
library-dirs: ${pkgroot}/../lib/{triple}-ghc-9.10.3/ghc-bignum-1.3-0000
dynamic-library-dirs: ${pkgroot}/../lib/{triple}-ghc-9.10.3
extra-libraries: gmp"""

_DARWIN_RTS_CONF = """name: rts
include-dirs:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3/rts-1.0.2/include
    /Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/usr/include/ffi
library-dirs:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3/rts-1.0.2
    /Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/usr/lib
library-dirs-static:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3/rts-1.0.2
    /Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/usr/lib
dynamic-library-dirs:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3
    /Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/usr/lib
extra-libraries: m dl ffi"""

_DARWIN_RTS_CONF_WITHOUT_SDK = """name: rts
include-dirs:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3/rts-1.0.2/include
library-dirs:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3/rts-1.0.2
library-dirs-static:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3/rts-1.0.2
dynamic-library-dirs:
    ${pkgroot}/../lib/aarch64-osx-ghc-9.10.3
extra-libraries: m dl ffi"""

_RTS_CONF = """name: rts
library-dirs: ${pkgroot}/../lib/aarch64-linux-ghc-9.10.3/rts-1.0.2
dynamic-library-dirs: ${pkgroot}/../lib/aarch64-linux-ghc-9.10.3
extra-libraries: m rt dl ffi"""

_DB_RTS_CONF = """name:                 rts
version:              1.0.2
id:                   rts-1.0.2
description:
    The GHC runtime system.

library-dirs:         ${pkgroot}/../lib/x86_64-linux-ghc-9.10.3/rts-1.0.2
dynamic-library-dirs: ${pkgroot}/../lib/x86_64-linux-ghc-9.10.3
hs-libraries:         HSrts-1.0.2 Cffi
extra-libraries:      m dl
include-dirs:         ${pkgroot}/../lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/include
ld-options:
    "-Wl,-u,a" "-Wl,-u,b"
    "-Wl,-u,c"
haddock-html:         ${pkgroot}/../../doc/html/libraries/rts-1.0.2
"""

_DB_BASE_CONF = """name: base
version: 4.20.2.0
id: base-4.20.2.0-f6da
library-dirs: ${pkgroot}\\x86_64-windows-ghc-9.10.3\\base-4.20.2.0-f6da
hs-libraries: HSbase-4.20.2.0-f6da
depends: rts-1.0.2 ghc-prim-0.12.0
"""

_DB_FILES = {
    "lib/x86_64-linux-ghc-9.10.3": ["libHSrts-1.0.2-ghc9.10.3.so", "libHSrts-1.0.2_thr-ghc9.10.3.so", "libffi.so", "libffi.so.8", "libgmp.so.10"],
    "lib/x86_64-linux-ghc-9.10.3/rts-1.0.2": ["libCffi.a", "libHSrts-1.0.2.a", "libHSrts-1.0.2_p.a", "libHSrts-1.0.2_thr.a"],
    "lib/x86_64-windows-ghc-9.10.3/base-4.20.2.0-f6da": ["libHSbase-4.20.2.0-f6da-ghc9.10.3.dll", "libHSbase-4.20.2.0-f6da.a"],
}

_LIBDIR_FILES = [
    "lib/base/Prelude.dyn_hi",
    "lib/base/Prelude.hi",
    "lib/base/Prelude.p_dyn_hi",
    "lib/base/Prelude.p_hi",
    "lib/libHSbase-ghc9.dylib",
    "lib/libHSbase.a",
    "lib/libHSbase_p-ghc9.dylib",
    "lib/libHSbase_p.a",
    "lib/libHSrts_thr-ghc9.so",
    "lib/libHSrts_thr_debug_p-ghc9.so",
]

def _exec_path(value, repo):
    """Returns the text a + chain of generated BUILD text gives in the repository `repo`."""
    return "".join([repo if type(part) == "struct" and part.kind == "repo_name" else part for part in value.args])

def _package_db_checks():
    rts = package_conf(_DB_RTS_CONF)
    base = package_conf(_DB_BASE_CONF)
    imports = package_imports([base, rts], "lib", {"lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/include": ["Rts.h", "rts/Flags.h"]}, _DB_FILES)
    targets = build_targets(imports.build)
    rts_import = targets["rts"].kwargs
    return [
        expect_equal("a conf folds continuation lines and unquotes ld options", rts.ld_options, ["-Wl,-u,a", "-Wl,-u,b", "-Wl,-u,c"]),
        expect_equal("a conf splits list fields on whitespace", (rts.hs_libraries, base.depends), (["HSrts-1.0.2", "Cffi"], ["rts-1.0.2", "ghc-prim-0.12.0"])),
        expect_equal("a conf leaves fields it does not read out", hasattr(rts, "description"), False),
        expect_equal(
            "boot packages name their dependencies without the id of the build",
            boot_packages([package_conf(_DB_BASE_CONF.replace(" ghc-prim-0.12.0", "")), rts]),
            {"base": {"depends": ["rts"], "version": "4.20.2.0"}, "rts": {"depends": [], "version": "1.0.2"}},
        ),
        expect_equal("pkgroot paths resolve inside the bindist", bindist_path("${pkgroot}/../lib/x/rts", "lib"), "lib/x/rts"),
        expect_equal("windows pkgroot paths resolve inside the bindist", bindist_path("${pkgroot}\\x\\rts", "lib"), "lib/x/rts"),
        expect_equal("topdir is the library dir", bindist_path("$topdir", "lib"), "lib"),
        expect_equal("quoted paths resolve", bindist_path("\"${pkgroot}/../doc/html\"", "lib"), "doc/html"),
        expect_equal("paths above the repository resolve to nothing", bindist_path("${pkgroot}/../../doc/html", "lib"), None),
        expect_equal("host paths resolve to nothing", bindist_path("/usr/lib", "lib"), None),
        expect_equal(
            "globs match only on star",
            [(pattern, name) for pattern, name, matches in [
                ("libffi.so", "libffi.so", True),
                ("libffi.so.*", "libffi.so", False),
                ("libffi.so.*", "libffi.so.8.1", True),
                ("libHSa-ghc*.so", "libHSa-ghc9.10.3.so", True),
                ("libHSa-ghc*.so", "libHSa-b-ghc9.10.3.so", False),
                ("lib*a*a", "liba", False),
                ("lib*a*a", "libaa", True),
            ] if glob_matches(pattern, name) != matches],
            [],
        ),
        expect_equal("rts libraries cover every runtime flavour", hs_library_patterns("rts", "HSrts-1.0.2", profiling = True), ["libHSrts-1.0.2_p.a", "libHSrts-1.0.2_thr_p.a", "libHSrts-1.0.2_debug_p.a", "libHSrts-1.0.2_thr_debug_p.a"]),
        expect_equal("shared C libraries drop the C prefix", hs_library_patterns("x", "Cffi", dynamic = True), ["libffi.so", "libffi.so.*", "libffi.dylib", "libffi.dll"]),
        expect_equal("package dirs resolve inside the bindist", package_dirs([rts], "lib"), (["lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/include"], ["lib/x86_64-linux-ghc-9.10.3", "lib/x86_64-linux-ghc-9.10.3/rts-1.0.2"])),
        expect_equal("an import lists the headers under its include dirs", rts_import["hdrs"], ["lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/include/Rts.h", "lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/include/rts/Flags.h"]),
        expect_equal("an import names its include dirs by exec path", [_exec_path(value, "r") for value in rts_import["includes"]], ["external/r/lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/include"]),
        expect_equal("an import links its ld options and extra libraries", rts_import["linkopts"], ["-Wl,-u,a", "-Wl,-u,b", "-Wl,-u,c", "-lm", "-ldl"]),
        expect_equal("an import takes the shared libraries of its flavours", rts_import["shared_libraries"], ["lib/x86_64-linux-ghc-9.10.3/libHSrts-1.0.2-ghc9.10.3.so", "lib/x86_64-linux-ghc-9.10.3/libHSrts-1.0.2_thr-ghc9.10.3.so", "lib/x86_64-linux-ghc-9.10.3/libffi.so", "lib/x86_64-linux-ghc-9.10.3/libffi.so.8"]),
        expect_equal("an import takes the static libraries of its flavours", rts_import["static_libraries"], ["lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/libHSrts-1.0.2.a", "lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/libHSrts-1.0.2_thr.a", "lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/libCffi.a"]),
        expect_equal("an import takes the profiling libraries", rts_import["static_profiling_libraries"], ["lib/x86_64-linux-ghc-9.10.3/rts-1.0.2/libHSrts-1.0.2_p.a"]),
        expect_equal("a windows import takes its dll", targets["base"].kwargs["shared_libraries"], ["lib/x86_64-windows-ghc-9.10.3/base-4.20.2.0-f6da/libHSbase-4.20.2.0-f6da-ghc9.10.3.dll"]),
        expect_equal("an import carries its id, version and deps", (targets["base"].kind, targets["base"].kwargs["id"], targets["base"].kwargs["version"], targets["base"].kwargs["deps"]), ("haskell_import", "base-4.20.2.0-f6da", "4.20.2.0", ["rts-1.0.2", "ghc-prim-0.12.0"])),
        expect_equal("each package id other than its name gets an alias", {name: (call.kind, call.kwargs.get("actual")) for name, call in targets.items() if call.kind == "alias"}, {"base-4.20.2.0-f6da": ("alias", "base"), "rts-1.0.2": ("alias", "rts")}),
        expect_equal("toolchain libraries follow the database order", imports.libraries, ["base", "rts"]),
    ]

def _setting_values(text):
    values = {}
    for line in text.split("\n"):
        entry = line.lstrip("[,").strip()
        if entry.startswith("("):
            key, value = json.decode("[" + entry[1:-1] + "]")
            values[key] = value
    return values

def _version_at_least(version, floor):
    return [int(part) for part in version.split(".")] >= [int(part) for part in floor.split(".")]

def _cell_checks(name):
    cell = CELLS[name]
    triple = cell.ghc_libdir_triple
    conf = package_conf(closure_library_dirs(_CONF.replace("{triple}", triple), CLOSURE_DIR))
    arch_dir = {"linux_x86_64": "x86_64-linux-gnu", "linux_arm64": "aarch64-linux-gnu", "macos_arm64": "", "windows_arm64": "", "windows_x86_64": ""}[name]
    return [
        expect_equal(name + " every library ships a license", [package.package for package in cell.runtime if package.libraries and package.license == ""], []),
        expect_equal(name + " every library ships a copyright", [package.package for package in cell.runtime if package.libraries and package.copyright == ""], []),
        expect_equal(name + " libraries come from its own architecture", [path for package in cell.runtime for path in package.libraries.values() if arch_dir not in path], []),
        expect_equal(name + " debs come from archive.debian.org before the dated snapshot", [package.package for package in cell.runtime if [url.split("/")[2] for url in runtime_urls(package)] != ["archive.debian.org", "snapshot.debian.org"]], []),
        expect_equal(name + " debs come from its own architecture", [package.deb for package in cell.runtime if not package.deb.endswith("_" + cell.deb_arch + ".deb")], []),
        expect_true(name + " ships the common libraries", "base" in toolchain_libraries(cell)),
        expect_equal(name + " gmp resolves in the closure", conf.library_dirs, ["${pkgroot}/../dx_closure/lib", "${pkgroot}/../lib/" + triple + "-ghc-9.10.3/ghc-bignum-1.3-0000"]),
        expect_equal(name + " shared gmp resolves in the closure", conf.dynamic_library_dirs, ["${pkgroot}/../dx_closure/lib", "${pkgroot}/../lib/" + triple + "-ghc-9.10.3"]),
        expect_equal(name + " gmp stays an extra library", conf.extra_libraries, ["gmp"]),
    ]

_SUBLIBRARY_CABAL = """cabal-version: 3.0
name: happy-lib
version: 2.1.7

common common-stanza
  build-depends: array

common modules
  exposed-modules: Happy.Grammar

library grammar
  import: common-stanza, modules
  build-depends:       base < 5, array

Library frontend
  build-depends:       base < 5, array, mtl, grammar
  exposed-modules:     Happy.Frontend,
                       Happy.Tabular

library tabular
  if impl(ghc >= 9)
    build-depends:
      base,
      -- grammar comes next
      happy-lib:grammar
  build-depends: frontend-extra

library
  build-depends: base >= 4.9 && < 5,
                 happy-lib:{frontend, tabular}

executable happy
  build-depends: base, grammar
"""

_COMMON_STANZA_CABAL = """cabal-version: 3.0
name: shared

common core-user
    build-depends: core

common shared
    import: core-user
    exposed-modules: Shared

library core
  exposed-modules: Core

library
  build-depends: base
  import: shared

library alias
  import: core-user
"""

def _checks():
    settings = ghc_settings(_SETTINGS)
    setting_values = _setting_values(settings)
    cross_settings = _setting_values(ghc_settings(_SETTINGS, "aarch64-linux-gnu"))
    hub = build_targets(hub_files()["lib/BUILD.bazel"])
    macos_stub = build_targets(stub_build(CELLS["macos_arm64"], CELLS["macos_arm64"], False, GHC_VERSION))
    cross_stub = build_targets(stub_build(CELLS["linux_x86_64"], CELLS["linux_arm64"], False, GHC_VERSION))
    windows_stub = build_targets(stub_build(CELLS["windows_x86_64"], CELLS["windows_x86_64"], False, GHC_VERSION))
    windows_settings_text = ghc_settings(_SETTINGS.replace("\"Merge objects command\", \"/usr/bin/ld.gold\"", "\"Merge objects command\", \"\"").replace("\"ar command\", \"/usr/bin/ar\"", "\"ar command\", \"$topdir/../mingw//bin/llvm-ar.exe\"").replace("\"windres command\", \"/bin/false\"", "\"windres command\", \"$topdir/../mingw//bin/llvm-windres.exe\"").replace("\"C compiler link flags\", \"--target=x86_64-linux-gnu -fuse-ld=gold\"", "\"C compiler link flags\", \"-fuse-ld=lld --rtlib=compiler-rt -D_UCRT\""))
    windows_settings = _setting_values(windows_settings_text)
    checks = [
        expect_equal("every cell is qualified", qualified_cells(), sorted(CELLS.keys())),
        expect_true("windows host runs the windows cell", cell_matches_host(CELLS["windows_x86_64"], "windows server 2022", "amd64")),
        expect_false("linux never runs the windows cell", cell_matches_host(CELLS["windows_x86_64"], "linux", "amd64")),
        expect_equal("hub files", sorted(hub_files().keys()), ["BUILD.bazel", "lib/BUILD.bazel"]),
        expect_equal("the GHC rule gets every cell field but the hub's", sorted({field: True for cell in ALL_CELLS.values() for field in dir(cell) if getattr(decode_cell(cell_pin(cell)), field, None) != getattr(cell, field)}), ["blocker", "deb_arch", "exec_compatible_with", "target_compatible_with"]),
        expect_equal("the hub holds no toolchain", hub_files()["BUILD.bazel"], ""),
        expect_equal("a cross cell sets the C and C++ compiler targets", (cross_settings["C compiler flags"], cross_settings["C++ compiler flags"]), ("--target=aarch64-linux-gnu", "--target=aarch64-linux-gnu")),
        expect_equal("the native code generator needs no llvm tools", llvm_toolchain_attrs(False), ""),
        expect_equal("macos links need no PE or ELF flags", ghc_flag_attrs(CELLS["macos_arm64"]), ""),
        expect_equal("linux cabal links drop the debug sections that hold GHC's link options", ghc_flag_attrs(CELLS["linux_x86_64"]), "\n    cabalopts = [\"--ghc-option=-optl-Wl,--strip-debug\"],"),
        expect_equal("only the linux cells drop debug sections in cabal links", sorted([name for name, cell in ALL_CELLS.items() if "--strip-debug" in ghc_flag_attrs(cell)]), sorted([name for name in ALL_CELLS if name.startswith("linux_")])),
        expect_equal("windows links write no PE timestamp", ghc_flag_attrs(CELLS["windows_x86_64"]), "\n    ghcopts = [\"-optl-Wl,--no-insert-timestamp\"],\n    cabalopts = [\"--ghc-option=-optl-Wl,--no-insert-timestamp\"],"),
        expect_equal("macos compiles name ghcversion.h by its exec path", ghc_flag_attrs(CELLS["macos_arm64"], "lib/rts-1/include/ghcversion.h"), "\n    ghcopts = [\"-ghcversion-file=\" + \"external/\" + repo_name() + \"/lib/rts-1/include/ghcversion.h\"],"),
        expect_equal("windows compiles name ghcversion.h and links write no PE timestamp", ghc_flag_attrs(CELLS["windows_x86_64"], "lib/rts-1/include/ghcversion.h"), "\n    ghcopts = [\"-ghcversion-file=\" + \"external/\" + repo_name() + \"/lib/rts-1/include/ghcversion.h\"] + [\"-optl-Wl,--no-insert-timestamp\"],\n    cabalopts = [\"--ghc-option=-optl-Wl,--no-insert-timestamp\"],"),
        expect_equal("the llvm backend passes hermetic llc and opt", llvm_toolchain_attrs(True), "\n    llc = \"@llvm-project//llvm:llc\",\n    opt = \"@llvm-project//llvm:opt\","),
        expect_equal("a linux x86_64 host aliases linux arm64 to its cross cell", alias_repository("linux_arm64", "linux", "amd64"), "dx_haskell_toolchains__linux_x86_64_to_linux_arm64"),
        expect_equal("a linux arm64 host aliases linux arm64 to its own cell", alias_repository("linux_arm64", "linux", "aarch64"), "dx_haskell_toolchains__linux_arm64"),
        expect_equal("a linux x86_64 host has no cross cell for macos", alias_repository("macos_arm64", "linux", "amd64"), "dx_haskell_toolchains__macos_arm64"),
        expect_equal("a macos host aliases linux arm64 to its cross cell", build_targets(hub_files(host_os = "mac os x", host_arch = "aarch64")["lib/BUILD.bazel"])["gmp"].kwargs["actual"].args[0][":linux_arm64_platform"], "@dx_haskell_toolchains__macos_arm64_to_linux_arm64//:gmp"),
        expect_equal("a stub on another host declares a real toolchain", macos_stub["toolchain-impl"].kind, "haskell_toolchain"),
        expect_equal("a stub imports every library the hub aliases", macos_stub["toolchain-impl"].kwargs["libraries"], [":" + name for name in toolchain_libraries(CELLS["macos_arm64"])]),
        expect_equal("only a toolchain for another platform cross-compiles", [stub["toolchain-impl"].kwargs["cross_compile"] for stub in [macos_stub, cross_stub]], [False, True]),
        expect_equal(
            "a dbg build takes the toolchain, the compiler and its files from the profiling repository",
            {name: call.kwargs["actual"].args[0][":dbg"] for name, call in build_targets(profiling_aliases("p")).items() if call.kind == "alias"},
            {name: "@p//:" + name for name in ["ghc_exe", "ghc_files", "ghc_libraries", "toolchain-impl"]},
        ),
        expect_equal("a windows stub declares the mingw cc toolchain", windows_stub["cc-compiler-mingw64"].kind, "cc_toolchain"),
        expect_equal("a stub carries no incompatible targets", [value for value in build_strings(stub_build(CELLS["windows_x86_64"], CELLS["windows_x86_64"], False, GHC_VERSION)) if "incompatible" in value], []),
        expect_equal(
            "a platform without a cell gets the incompatible stub",
            {name: hub[name].kwargs["actual"].args[0]["//conditions:default"] for name in ["cabal", "ghc_exe", "ghc_files", "ghc_libraries", "gmp", "licenses"]},
            {name: ":unavailable" for name in ["cabal", "ghc_exe", "ghc_files", "ghc_libraries", "gmp", "licenses"]},
        ),
        expect_equal("the unavailable stub is incompatible everywhere", hub["unavailable"].kwargs["target_compatible_with"], unsupported("haskell")),
        expect_equal(
            "cross cell keeps the host library dir and takes the rest from the target",
            cross_libdir_moves(["settings", "package.conf.d", "x86_64-linux-ghc-%s-fb32" % GHC_VERSION], ["settings", "package.conf.d", "aarch64-linux-ghc-%s-7c1e" % GHC_VERSION], CELLS["linux_x86_64"], GHC_VERSION),
            (["settings", "package.conf.d"], ["settings", "package.conf.d", "aarch64-linux-ghc-%s-7c1e" % GHC_VERSION]),
        ),
        expect_equal(
            "the library dir takes the ABI suffix the bindist ships",
            ghc_library_dir_name(["settings", "x86_64-linux-ghc-%s-fb32" % GHC_VERSION, "aarch64-linux-ghc-%s-7c1e" % GHC_VERSION], CELLS["linux_x86_64"], GHC_VERSION),
            "x86_64-linux-ghc-%s-fb32" % GHC_VERSION,
        ),
        expect_equal("a library dir without an ABI suffix still matches", ghc_library_dir_name(["settings", "x86_64-windows-ghc-" + GHC_VERSION], CELLS["windows_x86_64"], GHC_VERSION), "x86_64-windows-ghc-" + GHC_VERSION),
        expect_equal("x86_64 musl ghc runs under its own loader", musl_argv(musl_config(MUSL_CELLS["linux_x86_64_musl"], "lib/x86_64-linux-ghc-0709"), "/r", "/w", "ghc"), ["/r/dx_closure/lib/ld-musl-x86_64.so.1", "--library-path", "/r/dx_closure/lib:/r/lib/x86_64-linux-ghc-0709", "/r/bin/ghc", "-B/r/lib", "-pgmL/w/unlit", "-pgmi/w/ghc-iserv"]),
        expect_equal("arm64 musl ghc runs under the shipped loader", musl_argv(musl_config(MUSL_CELLS["linux_arm64_musl"], "lib/aarch64-linux-ghc-7c1e"), "/r", "/w", "ghc")[:3], ["/r/dx_closure/lib/ld-musl-aarch64.so.1", "--library-path", "/r/dx_closure/lib:/r/lib/aarch64-linux-ghc-7c1e"]),
        expect_equal("musl ghc-pkg names the global database", musl_argv(musl_config(MUSL_CELLS["linux_arm64_musl"], "lib/aarch64-linux-ghc-7c1e"), "/r", "/w", "ghc-pkg")[3:], ["/r/bin/ghc-pkg", "--global-package-db=/r/lib/package.conf.d"]),
        expect_equal("musl runghc runs the linked ghc", musl_argv(musl_config(MUSL_CELLS["linux_arm64_musl"], "lib/aarch64-linux-ghc-7c1e"), "/r", "/w", "runghc")[3:], ["/r/bin/runghc", "-f", "/w/ghc"]),
        expect_equal("musl hsc2hs names the bindist template", musl_argv(musl_config(MUSL_CELLS["linux_arm64_musl"], "lib/aarch64-linux-ghc-7c1e"), "/r", "/w", "hsc2hs")[3:], ["/r/bin/hsc2hs", "--template=/r/lib/template-hsc.h"]),
        expect_equal("musl unlit takes no extra flags", musl_argv(musl_config(MUSL_CELLS["linux_arm64_musl"], "lib/aarch64-linux-ghc-7c1e"), "/r", "/w", "unlit")[3:], ["/r/bin/unlit"]),
        expect_equal("every tool a musl flag names is linked", [arg for args in MUSL_TOOL_ARGS.values() for arg in args if "{bin}/" in arg and arg.partition("{bin}/")[2] not in MUSL_TOOL_ARGS], []),
        expect_equal("musl apks pin sha256", [(cell, package.package) for cell in sorted(MUSL_CELLS) for package in MUSL_CELLS[cell].apks if len(package.sha256) != 64], []),
        expect_equal("musl apks match the cell arch", [(cell, package.package) for cell, arch in [("linux_arm64_musl", "aarch64"), ("linux_x86_64_musl", "x86_64")] for package in MUSL_CELLS[cell].apks if "/main/%s/" % arch not in package.url], []),
        expect_equal("host gcc library dirs move into the closure", host_cxx_library_dirs("library-dirs:         /usr/lib/gcc/aarch64-alpine-linux-musl/12.2.1/../../../../lib\nname: x", "dx_closure"), "library-dirs: ${pkgroot}/../dx_closure/lib\nname: x"),
        expect_equal("C++ code links the LLVM C++ library", package_conf(llvm_cxx_library("name: x\nextra-libraries:      stdc++")).ld_options, ["-Wl,-lc++", "-Wl,-lc++abi", "-Wl,-lunwind"]),
        expect_equal("other extra libraries stay", llvm_cxx_library(_RTS_CONF), _RTS_CONF),
        expect_equal("closure library dir is added once", closure_library_dirs(closure_library_dirs(_RTS_CONF, CLOSURE_DIR), CLOSURE_DIR), closure_library_dirs(_RTS_CONF, CLOSURE_DIR)),
        expect_equal("musl rts finds libm in the closure", package_conf(closure_library_dirs(_RTS_CONF, CLOSURE_DIR)).dynamic_library_dirs, ["${pkgroot}/../dx_closure/lib", "${pkgroot}/../lib/aarch64-linux-ghc-9.10.3"]),
        expect_true("rts links extra libraries", links_extra_libraries(_RTS_CONF)),
        expect_false("a conf without extra libraries is left alone", links_extra_libraries("name: x\nlibrary-dirs: y")),
        expect_true("glibc floor covers the bindist", _version_at_least(GLIBC_FLOOR, "2.28")),
        expect_equal("cells without a runtime closure ship the gmp license", [name for name, cell in ALL_CELLS.items() if not cell.runtime and not getattr(cell, "gmp_license", False)], []),
        expect_equal("both linux cells ship the same runtime packages", [package.package for package in CELLS["linux_arm64"].runtime], [package.package for package in CELLS["linux_x86_64"].runtime]),
        expect_true("arm64 mac runs the macos cell", cell_matches_host(CELLS["macos_arm64"], "mac os x", "aarch64")),
        expect_false("linux never runs the macos cell", cell_matches_host(CELLS["macos_arm64"], "linux", "aarch64")),
        expect_true("amd64 host runs the amd64 cell", cell_matches_host(CELLS["linux_x86_64"], "Linux", "amd64")),
        expect_true("x86_64 host runs the amd64 cell", cell_matches_host(CELLS["linux_x86_64"], "linux", "x86_64")),
        expect_false("amd64 host never runs the arm64 cell", cell_matches_host(CELLS["linux_arm64"], "linux", "amd64")),
        expect_true("aarch64 host runs the arm64 cell", cell_matches_host(CELLS["linux_arm64"], "linux", "aarch64")),
        expect_true("arm64 host runs the arm64 cell", cell_matches_host(CELLS["linux_arm64"], "linux", "arm64")),
        expect_false("arm64 host never runs the amd64 cell", cell_matches_host(CELLS["linux_x86_64"], "linux", "aarch64")),
        expect_false("other systems run no linux cell", cell_matches_host(CELLS["linux_x86_64"], "mac os x", "x86_64")),
        expect_false("settings name no host path", host_path(settings)),
        expect_false("windows settings keep bundled mingw paths", host_path(windows_settings_text)),
        expect_equal(
            "windows settings keep the bundled tools and link flags",
            {key: windows_settings[key] for key in ["windres command", "Merge objects command", "C compiler link flags", "ar command"]},
            {
                "C compiler link flags": "-fuse-ld=lld --rtlib=compiler-rt -D_UCRT",
                "Merge objects command": "",
                "ar command": "$topdir/../mingw//bin/llvm-ar.exe",
                "windres command": "$topdir/../mingw//bin/llvm-windres.exe",
            },
        ),
        expect_true("a drive path is a host path", host_path("(\"ar command\", \"C:\\\\tools\\\\ar.exe\")")),
        expect_true("an absolute path is a host path", host_path("(\"ar command\", \"/usr/bin/ar\")")),
        expect_false("a tooldir path is not a host path", host_path("(\"ar command\", \"$tooldir/ar\")")),
        expect_equal("nested import libraries are dropped", dropped_import_libs(["mingw/lib/libz.dll.a", "mingw/lib/libz.a", "mingw/x/y/libc++.dll.a"]), ["mingw/lib/libz.dll.a", "mingw/x/y/libc++.dll.a"]),
        expect_equal("boot packages only depend on boot packages", [
            "{}: {}".format(name, dependency)
            for platform in lock_platforms().values()
            for name, package in platform["packages"].items()
            for dependency in package["depends"]
            if dependency not in platform["packages"]
        ], []),
        expect_equal(
            "a GHC with profiling files drops only the shared ones",
            unused_profiling_files(_LIBDIR_FILES, static = False),
            ["lib/base/Prelude.p_dyn_hi", "lib/libHSbase_p-ghc9.dylib", "lib/libHSrts_thr_debug_p-ghc9.so"],
        ),
        expect_equal(
            "a GHC without profiling files keeps every other file",
            [path for path in _LIBDIR_FILES if path not in unused_profiling_files(_LIBDIR_FILES, static = True)],
            ["lib/base/Prelude.dyn_hi", "lib/base/Prelude.hi", "lib/libHSbase-ghc9.dylib", "lib/libHSbase.a", "lib/libHSrts_thr-ghc9.so"],
        ),
        expect_equal("Win32 is compatible on the windows cell", hub["Win32"].kwargs["target_compatible_with"].args[0], {":windows_arm64_platform": [], ":windows_x86_64_platform": [], "//conditions:default": unsupported("haskell")}),
        expect_equal(
            "base is compatible on every qualified cell",
            hub["base"].kwargs["target_compatible_with"].args[0],
            {":{}_platform".format(cell): [] for cell in ["linux_arm64_musl", "linux_x86_64_musl", "linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]} | {"//conditions:default": unsupported("haskell")},
        ),
        expect_equal(
            "host programs come from the cc toolchain and host link flags are dropped",
            {key: setting_values[key] for key in ["C compiler command", "Merge objects command", "otool command", "install_name_tool command", "C compiler link flags"]},
            {
                "C compiler command": NO_HOST_TOOL,
                "C compiler link flags": "",
                "Merge objects command": NO_HOST_TOOL,
                "install_name_tool command": NO_HOST_TOOL,
                "otool command": NO_HOST_TOOL,
            },
        ),
        expect_equal("darwin rts conf drops only the host sdk lines", drop_host_sdk_dirs(_DARWIN_RTS_CONF), _DARWIN_RTS_CONF_WITHOUT_SDK),
        expect_equal("linux conf is unchanged", drop_host_sdk_dirs(_CONF), _CONF),
        expect_equal("bundled programs stay relative", setting_values["unlit command"], "$topdir/../bin/unlit"),
    ]
    archive = {"sha256": "a" * 64, "strip_prefix": "x-1.0", "urls": ["https://hackage.haskell.org/package/x-1.0/x-1.0.tar.gz"]}
    lock = {"schema": 1, "packages": [
        {"name": "alex", "version": "3.5", "archives": [archive], "deps": [], "extra": {"cabal_components": ["exe:alex"]}},
        {"name": "lib", "version": "1.0", "archives": [archive], "deps": ["alex"], "extra": {"cabal_components": ["lib"], "cabal_deps": ["alex", "base", "sub:inner"], "cabal_tools": ["alex:alex"]}},
        {"name": "sub", "version": "1.0", "archives": [archive], "deps": [], "extra": {"cabal_components": ["lib", "lib:inner"]}},
    ]}
    package = lock["packages"][1]
    cells = ["linux_x86_64", "windows_x86_64"]
    build = build_targets(package_build("lib", "1.0", components(package), package_deps("hub", lock, package, cells), tool_labels("hub", package, cells), {"": {"deps": [], "empty": False}}))["lib"].kwargs
    unoptimized = build_targets(package_build("lib", "1.0", ["lib", "exe:tool"], {"linux_x86_64": []}, {"linux_x86_64": []}, {"": {"deps": [], "empty": False}}, unoptimized = True))
    libraries = cabal_libraries(_SUBLIBRARY_CABAL)
    happy = build_targets(package_build("happy-lib", "2.1.7", ["lib", "exe:happy"], {"linux_x86_64": ["@hub_base//:base"]}, {"linux_x86_64": []}, libraries))
    split_lock = {"schema": 1, "packages": [
        {"name": "posix-only", "version": "1.0", "archives": [archive], "extra": {"cabal_components": ["exe:gen", "lib"], "cabal_deps": ["base"], "cabal_platforms": ["linux_x86_64"]}},
        {"name": "top", "version": "1.0", "archives": [archive], "extra": {
            "cabal_components": ["lib"],
            "cabal_deps": ["base"],
            "cabal_flags": ["-pkg-config"],
            "cabal_platform_flags": {"windows_x86_64": ["native"]},
            "cabal_platform_deps": {"linux_x86_64": ["posix-only", "unix"], "windows_x86_64": ["Win32", "posix-only"]},
            "cabal_platform_tools": {"linux_x86_64": ["posix-only:gen"]},
            "cabal_setup_deps": ["Cabal", "posix-only"],
        }},
    ]}
    posix_only, top = split_lock["packages"]
    flagged = build_targets(package_build("top", "1.0", ["lib", "exe:tool"], {cell: [] for cell in cells}, {cell: [] for cell in cells}, {"": {"deps": [], "empty": False}}, flags = {"linux_x86_64": ["-pkg-config"], "windows_x86_64": ["-pkg-config"]}, setup_deps = {cell: ["@hub_doctest//:doctest"] for cell in cells}))
    checks += [
        expect_equal("cabal libraries name every library stanza with its sibling deps", {name: library["deps"] for name, library in libraries.items()}, {"grammar": [], "frontend": ["grammar"], "tabular": ["grammar"], "": ["frontend", "tabular"]}),
        expect_equal("a library takes the sibling deps and the modules of the common stanzas it imports, also through another one", cabal_libraries(_COMMON_STANZA_CABAL), {
            "": {"deps": ["core"], "empty": False},
            "alias": {"deps": ["core"], "empty": True},
            "core": {"deps": [], "empty": False},
        }),
        expect_equal("libraries without modules are empty", sorted([name for name, library in libraries.items() if library["empty"]]), ["", "tabular"]),
        expect_equal("the package declares one target per library and executable", {name: target.kind for name, target in happy.items()}, {
            "empty_library": "haskell_cabal_args",
            "happy-lib": "haskell_cabal_library",
            "happy-lib-exe-happy": "haskell_cabal_binary",
            "happy-lib-lib-frontend": "haskell_cabal_library",
            "happy-lib-lib-grammar": "haskell_cabal_library",
            "happy-lib-lib-tabular": "haskell_cabal_library",
        }),
        expect_equal("the empty cabal args are empty", happy["empty_library"].kwargs["is_empty"], True),
        expect_equal("only empty libraries build with the empty cabal args", sorted([name for name, target in happy.items() if target.kwargs.get("cabal_args") == ":empty_library"]), ["happy-lib", "happy-lib-lib-tabular"]),
        expect_equal("a library with only c sources is not empty", cabal_libraries("name: a\nlibrary\n  include-dirs: cbits\n  c-sources:\n    cbits/a.c\n"), {"": {"deps": [], "empty": False}}),
        expect_equal("a cabal file without sublibraries has only the main library", cabal_libraries("name: a\nlibrary\n  build-depends: base\n  exposed-modules: A\n"), {"": {"deps": [], "empty": False}}),
        expect_equal(
            "a sublibrary builds as its own component of the package",
            {key: happy["happy-lib-lib-frontend"].kwargs[key] for key in ["package_name", "version", "haddock", "sublibrary_name"]},
            {"package_name": "happy-lib", "version": "2.1.7", "haddock": False, "sublibrary_name": "frontend"},
        ),
        expect_equal("a sublibrary depends on its siblings", happy["happy-lib-lib-frontend"].kwargs["deps"], ["@hub_base//:base", ":happy-lib-lib-grammar"]),
        expect_equal("the main library depends on its sublibraries", happy["happy-lib"].kwargs["deps"], ["@hub_base//:base", ":happy-lib-lib-frontend", ":happy-lib-lib-tabular"]),
        expect_equal("executables see every library of the package and the GMP they link", happy["happy-lib-exe-happy"].kwargs["deps"], ["@hub_base//:base", "@dx_haskell_toolchains//lib:gmp", ":happy-lib", ":happy-lib-lib-frontend", ":happy-lib-lib-grammar", ":happy-lib-lib-tabular"]),
        expect_equal("a package keeps the optimization of cabal", build["cabalopts"], ["--ghc-option=-fobject-determinism"]),
        expect_equal("an unoptimized package compiles its library and executables with -O0 in fastbuild only", [unoptimized[name].kwargs["cabalopts"].args for name in ["lib", "lib-exe-tool"]], [[
            ["--ghc-option=-fobject-determinism"],
            struct(args = [{str(Label("//haskell/private/toolchain:fastbuild")): ["--ghc-option=-O0"], "//conditions:default": []}], kind = "select", kwargs = {}),
        ]] * 2),
        expect_equal("package build renders tools", build["tools"], ["@hub_alex//:alex-exe-alex"]),
        expect_equal("package build resolves the mingw C toolchain on windows only", build["ghc_mingw"], struct(args = [], kind = "ghc_mingw_on_windows", kwargs = {})),
        expect_equal("package build keeps the haskell platform guard and allows the planned cells", build["target_compatible_with"].args, [
            struct(args = [], kind = "haskell_compatible_with", kwargs = {}),
            struct(args = [{
                "@dx_haskell_toolchains//lib:linux_x86_64_platform": [],
                "@dx_haskell_toolchains//lib:windows_x86_64_platform": [],
                "//conditions:default": unsupported("haskell"),
            }], kind = "select", kwargs = {}),
        ]),
        expect_equal("lock deps point at their repositories and other deps at GHC boot packages", build["deps"], ["@dx_haskell_toolchains//lib:base", "@hub_alex//:alex", "@hub_sub//:sub-lib-inner"]),
        expect_equal("a dep the lock does not plan for a cell is the GHC boot package there", package_deps("hub", split_lock, top, cells), {
            "linux_x86_64": ["@dx_haskell_toolchains//lib:base", "@dx_haskell_toolchains//lib:unix", "@hub_posix-only//:posix-only"],
            "windows_x86_64": ["@dx_haskell_toolchains//lib:Win32", "@dx_haskell_toolchains//lib:base", "@dx_haskell_toolchains//lib:posix-only"],
        }),
        expect_equal("a tool belongs to the cells whose plan has it", tool_labels("hub", top, cells), {"linux_x86_64": ["@hub_posix-only//:posix-only-exe-gen"], "windows_x86_64": []}),
        expect_equal("the flags of a package are those of each cell", package_flags(top, cells), {"linux_x86_64": ["-pkg-config"], "windows_x86_64": ["-pkg-config", "native"]}),
        expect_equal("every component is configured with the flags of its package", [flagged[name].kwargs["flags"] for name in ["top", "top-exe-tool"]], [["-pkg-config"]] * 2),
        expect_equal("setup deps are lock packages, else boot packages", package_deps("hub", split_lock, top, cells, "setup_deps")["linux_x86_64"], ["@dx_haskell_toolchains//lib:Cabal", "@hub_posix-only//:posix-only"]),
        expect_equal("every component gets the setup deps of its package", [flagged[name].kwargs["setup_deps"] for name in ["top", "top-exe-tool"]], [["@hub_doctest//:doctest"]] * 2),
        expect_equal("a package on its default flags names none", "flags" in build, False),
        expect_equal("a package has deps only on the cells it is planned for", package_deps("hub", split_lock, posix_only, cells), {"linux_x86_64": ["@dx_haskell_toolchains//lib:base"]}),
        expect_equal("labels every cell has are no select", render_labels({"linux_x86_64": ["a", "b"], "windows_x86_64": ["a", "b"]}), '["a", "b"]'),
        expect_equal("labels only some cells have are selected on them", render_labels({"linux_x86_64": ["a", "b"], "macos_arm64": ["a"], "windows_x86_64": ["a", "c"]}), '["a"] + select({"@dx_haskell_toolchains//lib:linux_x86_64_platform": ["b"], "@dx_haskell_toolchains//lib:windows_x86_64_platform": ["c"], "//conditions:default": []})'),
        expect_false("lock deps alone do not name boot packages", "@dx_haskell_toolchains//lib:base" in package_deps("hub", lock, lock["packages"][1] | {"extra": {"cabal_components": ["lib"]}}, cells)["linux_x86_64"]),
    ]
    pinned = {"name": "pinned", "version": "1.0", "archives": [archive], "extra": {"cabal_revision": {"number": 2, "sha256": "b" * 64}}}
    checks += [
        expect_equal("pinned packages have no pin problem", pin_problems({"packages": [pinned]}), []),
        expect_equal("an empty cabal digest of a revision names the package", pin_problems({"packages": [pinned | {"name": "revised", "extra": {"cabal_revision": {"number": 1, "sha256": ""}}}]}), ['package revised has cabal revision sha256 "", expected 64 lowercase hex characters']),
        expect_equal("revision 0 needs no cabal digest", pin_problems({"packages": [pinned | {"extra": {"cabal_revision": {"number": 0, "sha256": ""}}}]}), []),
        expect_equal("a package needs one sdist archive", pin_problems({"packages": [pinned | {"name": "none", "archives": []}]}), ["package none has 0 archives, expected 1"]),
        expect_false("an uppercase digest is no sha256", is_sha256("A" * 64)),
        expect_false("a 65 character digest is no sha256", is_sha256("a" * 65)),
        expect_true("64 lowercase hex characters are a sha256", is_sha256("0123456789abcdef" * 4)),
    ]
    checks += _package_db_checks()
    for name in sorted(CELLS.keys()):
        checks += _cell_checks(name)
    return checks

haskell_metadata_tests = load_tests(_checks)

_HASKELL_TOOLCHAIN = Label("@rules_haskell//haskell:toolchain")

def _ghc_pkg_inputs_test_impl(ctx):
    env = unittest.begin(ctx)
    toolchain = ctx.toolchains[_HASKELL_TOOLCHAIN]
    inputs = toolchain.tools_config.tools_for_ghc_pkg
    asserts.equals(env, [], [f.path for f in toolchain.bindir if f not in inputs])
    database = [f.basename for f in toolchain.libdir if f.dirname.endswith("/package.conf.d")]
    asserts.true(env, "package.cache" in database, "the toolchain has no package cache")
    asserts.equals(env, [], [name for name in database if name.endswith(".conf")], "ghc-pkg takes the cache for stale when a .conf file is newer")
    return unittest.end(env)

ghc_pkg_inputs_test = unittest.make(
    _ghc_pkg_inputs_test_impl,
    toolchains = [_HASKELL_TOOLCHAIN],
)

def _is_profiling_file(f):
    return f.extension == "p_hi" or f.basename.endswith("_p.a")

def _profiling_inputs(action):
    return [f.path for f in action.inputs.to_list() if _is_profiling_file(f)]

def _ghc_profiling_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, ctx.attr.mnemonic)
    asserts.true(env, len(actions) > 0, "no %s action" % ctx.attr.mnemonic)
    asserts.equals(env, [ctx.attr.profiling for _ in actions], [len(_profiling_inputs(a)) > 0 for a in actions])
    return analysistest.end(env)

_ghc_profiling_inputs_off_test = analysistest.make(
    _ghc_profiling_inputs_test_impl,
    attrs = {"mnemonic": attr.string(default = "HaskellBuildLibrary"), "profiling": attr.bool(default = False)},
)

_ghc_profiling_inputs_on_test = analysistest.make(
    _ghc_profiling_inputs_test_impl,
    attrs = {"mnemonic": attr.string(default = "HaskellBuildLibraryProf"), "profiling": attr.bool(default = True)},
    config_settings = {"//command_line_option:compilation_mode": "dbg"},
)

def ghc_profiling_inputs_tests(name, target, size, target_compatible_with):
    """Asserts GHC actions stage the toolchain's profiling files only in dbg mode."""
    _ghc_profiling_inputs_off_test(name = name + "_off", size = size, target_under_test = target, target_compatible_with = target_compatible_with)
    _ghc_profiling_inputs_on_test(name = name + "_on", size = size, target_under_test = target, target_compatible_with = target_compatible_with)
    native.test_suite(name = name, tests = [name + "_off", name + "_on"])

def _staged(f, inputs):
    parts = f.path.split("/")
    return any(["/".join(parts[:end]) in inputs for end in range(len(parts), 0, -1)])

def _check_ghc_inputs(env, files):
    inputs = {f.path: True for f in files}
    names = {f.owner.name: True for f in files if "dx_haskell_toolchains" in f.owner.repo_name}
    directories = [LIBDIR, CLOSURE_DIR]
    asserts.equals(env, directories if env.ctx.attr.directories else [], [name for name in directories if name in names], "GHC's directories")
    asserts.equals(env, not env.ctx.attr.directories, any([name.endswith(".hi") for name in names]), "GHC's single interface files")
    ghc_files = env.ctx.files.ghc_files
    asserts.equals(env, env.ctx.attr.profiling, any([_is_profiling_file(f) for f in ghc_files]), "GHC's repository holds profiling files")
    asserts.equals(env, [], [f.path for f in ghc_files if not _staged(f, inputs)][:10], "GHC's files missing from the inputs")

def _action_ghc_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, ctx.attr.mnemonic)
    if action:
        _check_ghc_inputs(env, action.inputs.to_list())
    return analysistest.end(env)

def _runghc_ghc_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    _check_ghc_inputs(env, analysistest.target_under_test(env)[DefaultInfo].files.to_list())
    return analysistest.end(env)

_GHC_INPUTS_ATTRS = {
    "directories": attr.bool(mandatory = True, doc = "Whether GHC's libdir is whole directories instead of single files."),
    "ghc_files": attr.label(mandatory = True, doc = "Every file of the GHC distribution."),
    "profiling": attr.bool(mandatory = True, doc = "Whether GHC's profiling files are inputs."),
}

_DBG = {"//command_line_option:compilation_mode": "dbg"}

_GHC_FILES_DBG = {
    "ghc_files": attr.label(mandatory = True, cfg = analysis_test_transition(settings = _DBG), doc = "Every file of the GHC distribution of a `dbg` build."),
}

_ACTION_GHC_INPUTS_ATTRS = _GHC_INPUTS_ATTRS | {
    "mnemonic": attr.string(mandatory = True, doc = "Mnemonic of the action whose inputs are checked."),
}

_action_ghc_inputs_test = analysistest.make(_action_ghc_inputs_test_impl, attrs = _ACTION_GHC_INPUTS_ATTRS)

_action_ghc_inputs_dbg_test = analysistest.make(_action_ghc_inputs_test_impl, attrs = _ACTION_GHC_INPUTS_ATTRS | _GHC_FILES_DBG, config_settings = _DBG)

_runghc_ghc_inputs_test = analysistest.make(_runghc_ghc_inputs_test_impl, attrs = _GHC_INPUTS_ATTRS)

_runghc_ghc_inputs_dbg_test = analysistest.make(_runghc_ghc_inputs_test_impl, attrs = _GHC_INPUTS_ATTRS | _GHC_FILES_DBG, config_settings = _DBG)

# Why: the select is the value the test expects on each platform; the test runs on all of them.
_GHC_INPUTS_KWARGS = {
    "directories": select({
        "@platforms//os:windows": False,
        "//conditions:default": True,
    }),
    "ghc_files": "//haskell:ghc_files",
    "size": "small",
}

def hsc2hs_inputs_test(name, library, **kwargs):
    """Asserts the hsc2hs action takes all of GHC."""
    _action_ghc_inputs_test(name = name, mnemonic = "HaskellHsc2hs", profiling = False, target_under_test = library, **(_GHC_INPUTS_KWARGS | kwargs))

def _hsc_coverage_source_test_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "HaskellBuildLibrary")
    if action:
        asserts.equals(env, ["hsc"], [f.extension for f in action.inputs.to_list() if f.basename.startswith("CharBits.") and f.is_source])
    return analysistest.end(env)

_hsc_coverage_source_test = analysistest.make(
    _hsc_coverage_source_test_impl,
    config_settings = {"//command_line_option:collect_code_coverage": True},
)

def hsc_coverage_source_test(name, library, **kwargs):
    """Asserts GHC gets the .hsc source under coverage, where hpc reads its modification time."""
    _hsc_coverage_source_test(name = name, size = "small", target_under_test = library, **kwargs)

def ghc_libdir_inputs_tests(name, library, **kwargs):
    """Asserts a Cabal action and its runghc take all of GHC as whole directories, on Windows as single files, and its profiling files only in dbg."""
    kwargs = _GHC_INPUTS_KWARGS | kwargs
    runghc = "@rules_haskell//haskell:runghc"
    _action_ghc_inputs_test(name = name + "_action", mnemonic = "HaskellCabalLibrary", profiling = False, target_under_test = library, **kwargs)
    _action_ghc_inputs_dbg_test(name = name + "_action_dbg", mnemonic = "HaskellCabalLibrary", profiling = True, target_under_test = library, **kwargs)
    _runghc_ghc_inputs_test(name = name + "_runghc", profiling = False, target_under_test = runghc, **kwargs)
    _runghc_ghc_inputs_dbg_test(name = name + "_runghc_dbg", profiling = True, target_under_test = runghc, **kwargs)

def _runfiles(target):
    return target[DefaultInfo].default_runfiles.files.to_list()

def _cabal_tool_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    cc_files = {f.short_path: True for f in ctx.files.cc_toolchain}
    asserts.true(env, len(cc_files) > 0, "the C toolchain has no files")
    asserts.equals(env, [], [f.path for f in _runfiles(ctx.attr.cc_wrapper) if f.short_path in cc_files][:10], "the C toolchain's files in cc_wrapper's runfiles")
    action = single_action(env, "HaskellCabalLibrary")
    if not action:
        return analysistest.end(env)
    inputs = [f.path for f in action.inputs.to_list()]
    asserts.true(env, strip_exe(action.env["CC_WRAPPER_CC_PATH"]) in [strip_exe(path) for path in inputs], "the C compiler is no input")
    wrapper, _, python_dir = action.env["PATH"].replace(";", ":").split(":")[0].partition(".runfiles/")
    asserts.equals(env, "cabal_wrapper", strip_exe(wrapper).split("/")[-1], "the program whose runfiles hold python3")
    asserts.true(env, python_dir in [f.short_path.removeprefix("../").rpartition("/")[0] for f in _runfiles(ctx.attr.cabal_wrapper)], "cabal_wrapper has no runfiles in %s" % python_dir)
    python_repo = "external/%s/" % python_dir.split("/")[0]
    asserts.equals(env, [], [path for path in inputs if path.startswith(python_repo)][:10], "Python's files among the inputs")
    return analysistest.end(env)

_cabal_tool_inputs_test = analysistest.make(
    _cabal_tool_inputs_test_impl,
    attrs = {
        "cabal_wrapper": attr.label(cfg = "exec", default = "@rules_haskell//haskell:cabal_wrapper", doc = "The program that runs Cabal."),
        "cc_toolchain": attr.label(cfg = "exec", default = "@rules_cc//cc:current_cc_toolchain", doc = "The C toolchain cc_wrapper falls back to."),
        "cc_wrapper": attr.label(cfg = "exec", default = "@rules_haskell//haskell:cc_wrapper", doc = "The C compiler GHC runs."),
    },
)

def cabal_tool_inputs_test(name, library, **kwargs):
    """Asserts a Cabal action stages the C toolchain only as its own input and Python only as runfiles."""
    _cabal_tool_inputs_test(name = name, size = "small", target_under_test = library, **kwargs)

def _haskell_repl_tools_test_impl(ctx):
    env = unittest.begin(ctx)
    runfiles = {f.path: True for f in _runfiles(ctx.attr.repl)}
    compiler = strip_exe(ctx.attr.cc_toolchain[cc_common.CcToolchainInfo].compiler_executable)
    asserts.true(env, ctx.executable.cc_wrapper.path in runfiles, "cc_wrapper is no runfile")
    asserts.true(env, compiler in [strip_exe(path) for path in runfiles], "%s is no runfile" % compiler)
    asserts.equals(env, [], [f.path for f in ctx.files.cc_toolchain if f.path not in runfiles][:10], "the C toolchain's files missing from the runfiles")
    return unittest.end(env)

haskell_repl_tools_test = unittest.make(
    _haskell_repl_tools_test_impl,
    attrs = {
        "cc_toolchain": attr.label(cfg = "exec", default = "@rules_cc//cc:current_cc_toolchain", doc = "The C toolchain cc_wrapper falls back to."),
        "cc_wrapper": attr.label(cfg = "exec", default = "@rules_haskell//haskell:cc_wrapper", doc = "The C compiler GHC runs.", executable = True),
        "repl": attr.label(mandatory = True, doc = "The haskell_repl under test."),
    },
    doc = "Asserts a REPL's runfiles hold cc_wrapper and the C toolchain of the execution platform.",
    toolchains = [_HASKELL_TOOLCHAIN] + use_cc_toolchain(),
)

_MACH_O_TOOLS = ["llvm-install-name-tool", "llvm-nm", "llvm-otool"]

_HOST_MACH_O_TOOLS = ["/usr/bin/codesign", "/usr/bin/install_name_tool", "/usr/bin/nm", "/usr/bin/otool"]

def _ghc_mach_o_tools_test_impl(ctx):
    env = analysistest.begin(ctx)
    text = "\n".join([part for a in analysistest.target_actions(env) for part in [a.content or ""] + (a.argv or [])])
    asserts.equals(env, [], [tool for tool in _HOST_MACH_O_TOOLS if tool in text])
    for mnemonic in ctx.attr.mnemonics:
        actions = actions_with_mnemonic(env, mnemonic)
        asserts.true(env, len(actions) > 0, "no %s action" % mnemonic)
        for action in actions:
            names = [f.basename for f in action.inputs.to_list()]
            asserts.equals(env, [], [tool for tool in _MACH_O_TOOLS if tool not in names], "%s has no pinned tool" % mnemonic)
    return analysistest.end(env)

_ghc_mach_o_tools_test = analysistest.make(
    _ghc_mach_o_tools_test_impl,
    attrs = {"mnemonics": attr.string_list()},
)

def ghc_mach_o_tools_tests(name, library, binary, size, target_compatible_with):
    """Asserts GHC actions on macOS read and change Mach-O files with the pinned LLVM tools, not with the host's Xcode."""
    macos = target_compatible_with + ["@platforms//os:macos"]
    _ghc_mach_o_tools_test(name = name + "_library", size = size, target_under_test = library, mnemonics = ["HaskellBuildLibrary", "HaskellLinkDynamicLibrary"], target_compatible_with = macos)
    _ghc_mach_o_tools_test(name = name + "_binary", size = size, target_under_test = binary, mnemonics = ["HaskellBuildBinary", "HaskellLinkBinary"], target_compatible_with = macos)
    native.test_suite(name = name, tests = [name + "_binary", name + "_library"])
