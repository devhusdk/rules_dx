"""Tests for the cgo toolchain check."""

load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//go/private:cgo.bzl", "RUST_LINKER_PREFERENCE", "WINDOWS_CGO_FLAG", "cgo_toolchain_error", "mingw_platforms", "missing_cgo_toolchain_error", "windows_cgo_settings")

visibility("private")

def _rejected(compiler):
    return "cgo needs the MinGW (GNU) ABI on Windows. The C++ toolchain is " + compiler + " for x86_64-pc-windows-msvc. rules_go would build the package without cgo. Build for a rules_dx Windows platform without --@rules_dx//go:windows_cgo=False, or set cgo = False."

def _platform(name):
    return str(Label("//tools/platforms:" + name))

def _linker(platform, moved, enabled = True):
    settings = {"//command_line_option:platforms": [_platform(platform)], RUST_LINKER_PREFERENCE: "rust", WINDOWS_CGO_FLAG: enabled}
    return windows_cgo_settings(settings, None, [_platform(p) for p in moved])[RUST_LINKER_PREFERENCE]

def cgo_toolchain_tests(name):
    starlark_test(
        name = name,
        mode = "load",
        checks = [
            expect_equal(
                "msvc-cl is rejected",
                cgo_toolchain_error("msvc-cl", "x86_64-pc-windows-msvc"),
                _rejected("msvc-cl"),
            ),
            expect_equal(
                "clang-cl is rejected",
                cgo_toolchain_error("clang-cl", "x86_64-pc-windows-msvc"),
                _rejected("clang-cl"),
            ),
            expect_equal(
                "clang on the MSVC ABI is rejected",
                cgo_toolchain_error("clang", "x86_64-pc-windows-msvc"),
                _rejected("clang"),
            ),
            expect_equal("clang on linux", cgo_toolchain_error("clang", "x86_64-unknown-linux-gnu"), ""),
            expect_equal("gcc on linux", cgo_toolchain_error("gcc", "x86_64-linux-gnu"), ""),
            expect_equal("mingw-gcc", cgo_toolchain_error("mingw-gcc", "x86_64-w64-mingw32"), ""),
            expect_equal("unknown compiler", cgo_toolchain_error("icx", "x86_64-unknown-linux-gnu"), ""),
            expect_equal("empty compiler", cgo_toolchain_error("", ""), ""),
            expect_equal(
                "Windows without C names the ABI before the language",
                missing_cgo_toolchain_error(True, "Add cc."),
                "cgo needs the MinGW (GNU) ABI on Windows. Build for a rules_dx Windows platform without --@rules_dx//go:windows_cgo=False, or set cgo = False. Add cc.",
            ),
            expect_equal(
                "Windows without a registered toolchain",
                missing_cgo_toolchain_error(True, ""),
                "cgo needs the MinGW (GNU) ABI on Windows. Build for a rules_dx Windows platform without --@rules_dx//go:windows_cgo=False, or set cgo = False. None is registered for the target platform.",
            ),
            expect_equal("another platform without C", missing_cgo_toolchain_error(False, "Add cc."), "cgo = True needs a C++ toolchain. Add cc."),
            expect_equal("another platform without a registered toolchain", missing_cgo_toolchain_error(False, ""), "cgo = True needs a C++ toolchain. None is registered for the target platform."),
            expect_equal("the MSVC host moves to the plain host", mingw_platforms(True, [_platform("windows_msvc_host")]), [_platform("windows_mingw_host")]),
            expect_equal("Windows x86_64 moves to MinGW", mingw_platforms(True, [_platform("windows_x86_64")]), [_platform("windows_x86_64_mingw")]),
            expect_equal("Windows arm64 moves to MinGW", mingw_platforms(True, [_platform("windows_arm64")]), [_platform("windows_arm64_mingw")]),
            expect_equal("Linux stays", mingw_platforms(True, [_platform("linux_x86_64")]), None),
            expect_equal("Windows stays without the flag", mingw_platforms(False, [_platform("windows_x86_64")]), None),
            expect_equal("Rust links a MinGW build with the C toolchain", _linker("windows_msvc_host", []), "none"),
            expect_equal("Rust links a move to MinGW with the C toolchain", _linker("linux_x86_64", ["windows_arm64"]), "none"),
            expect_equal("Rust keeps its linker inside a MinGW build", _linker("windows_x86_64_mingw", []), "none"),
            expect_equal("Rust keeps its linker on Linux", _linker("linux_x86_64", []), "rust"),
            expect_equal("Rust keeps its linker with MSVC", _linker("windows_msvc_host", [], enabled = False), "rust"),
        ],
    )
