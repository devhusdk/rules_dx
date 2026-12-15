"""Unit tests for the cc toolchain tool lookup of native coverage."""

load("//core:native_coverage.bzl", "dx_toolchain_tool", "dx_toolchain_tools")
load("//core/private/testing:defs.bzl", "expect_equal", "fake_file", "starlark_test")

def _toolchain(*paths):
    return struct(all_files = depset([fake_file(basename = path.rpartition("/")[2], path = path) for path in paths]))

def _paths(found):
    return {name: f.path for name, f in found.items()}

def native_coverage_tests(name):
    """Declares the unit test of dx_toolchain_tools and dx_toolchain_tool."""
    llvm = _toolchain("bin/clang", "bin/llvm-cov", "bin/llvm-profdata", "lib/llvm-cov")
    windows = _toolchain("bin/clang.exe", "bin/llvm-cov.exe", "bin/llvm-profdata.exe")
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("finds every requested tool", _paths(dx_toolchain_tools(llvm, ["llvm-cov", "llvm-profdata"])), {"llvm-cov": "bin/llvm-cov", "llvm-profdata": "bin/llvm-profdata"}),
            expect_equal("keys .exe files by the plain name", _paths(dx_toolchain_tools(windows, ["llvm-cov", "llvm-profdata"])), {"llvm-cov": "bin/llvm-cov.exe", "llvm-profdata": "bin/llvm-profdata.exe"}),
            expect_equal("leaves a missing tool out", _paths(dx_toolchain_tools(llvm, ["llvm-cov", "llvm-objcopy"])), {"llvm-cov": "bin/llvm-cov"}),
            expect_equal("no toolchain finds nothing", dx_toolchain_tools(None, ["llvm-cov"]), {}),
            expect_equal("single lookup takes the first match", dx_toolchain_tool(llvm, "llvm-cov").path, "bin/llvm-cov"),
            expect_equal("single lookup of a missing tool is None", dx_toolchain_tool(llvm, "llvm-objcopy"), None),
            expect_equal("single lookup without a toolchain is None", dx_toolchain_tool(None, "llvm-cov"), None),
        ],
        size = "small",
    )
