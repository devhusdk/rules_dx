"""Tests for the cgo toolchain check."""

load("//core/platforms:limits.bzl", "LIMITS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//go/private:cgo.bzl", "cgo_toolchain_error", "missing_cgo_toolchain_error")

visibility("private")

def _rejected(compiler):
    return LIMITS["go_cgo"]["reason"] + ". The C++ toolchain is " + compiler + " for x86_64-pc-windows-msvc. rules_go would build the package without cgo. Select a gcc or clang toolchain with the GNU ABI, or set cgo = False."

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
                LIMITS["go_cgo"]["reason"] + ". Set cgo = False, or register a gcc or clang toolchain with the GNU ABI. Add cc.",
            ),
            expect_equal(
                "Windows without a registered toolchain",
                missing_cgo_toolchain_error(True, ""),
                LIMITS["go_cgo"]["reason"] + ". Set cgo = False, or register a gcc or clang toolchain with the GNU ABI. None is registered for the target platform.",
            ),
            expect_equal("another platform without C", missing_cgo_toolchain_error(False, "Add cc."), "cgo = True needs a C++ toolchain. Add cc."),
            expect_equal("another platform without a registered toolchain", missing_cgo_toolchain_error(False, ""), "cgo = True needs a C++ toolchain. None is registered for the target platform."),
        ],
    )
