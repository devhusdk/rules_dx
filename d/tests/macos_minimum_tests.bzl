"""Analysis test that the macOS LDC cell compiles for the minimum macOS version of the build."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_d//d:toolchain.bzl", "d_toolchain")
load("//core/testing:defs.bzl", "target_test")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS")

visibility("private")

def _triple_impl(env, target):
    flags = target[platform_common.ToolchainInfo].d_toolchain_info.compiler_flags
    asserts.equals(env, ["-mtriple=arm64-apple-macosx13.5"], [flag for flag in flags if flag.startswith("-mtriple=")])

_triple_test = target_test(_triple_impl, config_settings = {"//command_line_option:macos_minimum_os": "13.5"})

def macos_minimum_tests(name, size):
    """Declares a toolchain with the flags of the macOS cell and the test that reads them."""
    d_toolchain(
        name = name + "_toolchain",
        compiler_flags = LDC_CELLS["macos_arm64"].compiler_flags,
        d_compiler = "@dx_prebuilt//dx:ocaml_dune",
        dub_tool = "@dx_prebuilt//dx:ocaml_dune",
        tags = ["manual"],
    )
    _triple_test(name = name, size = size, target_under_test = ":" + name + "_toolchain")
