"""Analysis tests for the Rust link flags and linker the Windows cross targets resolve to."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//rust/private:defs.bzl", "CLANG_CL_LINK_FLAGS")

_COMPILER = str(Label("//cc:compiler"))
_LINKER_PREFERENCE = str(Label("@rules_rust//rust/settings:toolchain_linker_preference"))
_RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"

_FlagsInfo = provider(doc = "The link flags a select resolved to.", fields = ["flags"])

def _probe_impl(ctx):
    return [_FlagsInfo(flags = ctx.attr.flags)]

_flags_probe = rule(
    implementation = _probe_impl,
    attrs = {"flags": attr.string_list()},
)

def _flags_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, CLANG_CL_LINK_FLAGS, analysistest.target_under_test(env)[_FlagsInfo].flags)
    return analysistest.end(env)

def _make(platform):
    return platform_analysistest(
        _flags_impl,
        config_settings = {
            "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
            _COMPILER: "llvm",
        },
    )

_windows_arm64_test = _make("windows_arm64")
_windows_x86_64_test = _make("windows_x86_64")

_LinkerInfo = provider(doc = "The linker preference and type of the resolved Rust toolchain.", fields = ["preference", "type"])

def _linker_probe_impl(ctx):
    toolchain = ctx.toolchains[_RUST_TOOLCHAIN_TYPE]
    return [_LinkerInfo(preference = toolchain.linker_preference, type = toolchain.linker_type)]

_linker_probe = rule(
    implementation = _linker_probe_impl,
    toolchains = [_RUST_TOOLCHAIN_TYPE],
)

def _linker_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[_LinkerInfo]
    asserts.equals(env, "direct", info.type)
    asserts.equals(env, "rust", info.preference)
    return analysistest.end(env)

def _make_linker(platform):
    return platform_analysistest(
        _linker_impl,
        config_settings = {
            "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
            _LINKER_PREFERENCE: "none",
        },
    )

_windows_arm64_linker_test = _make_linker("windows_arm64")
_windows_x86_64_linker_test = _make_linker("windows_x86_64")

def cross_link_tests(name, size = "small"):
    """Checks that the Windows cross platforms take the clang-cl Rust link flags and link with rust-lld without a linker preference."""
    probe = name + "_probe"
    _flags_probe(
        name = probe,
        flags = select({
            Label("//core/platforms:clang_cl"): CLANG_CL_LINK_FLAGS,
            "//conditions:default": [],
        }),
        tags = ["manual"],
    )
    _windows_arm64_test(name = name + "_windows_arm64", target_under_test = ":" + probe, size = size)
    _windows_x86_64_test(name = name + "_windows_x86_64", target_under_test = ":" + probe, size = size)
    linker_probe = name + "_linker_probe"
    _linker_probe(name = linker_probe, tags = ["manual"])
    _windows_arm64_linker_test(name = name + "_windows_arm64_linker", target_under_test = ":" + linker_probe, size = size)
    _windows_x86_64_linker_test(name = name + "_windows_x86_64_linker", target_under_test = ":" + linker_probe, size = size)
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_windows_arm64",
            ":" + name + "_windows_arm64_linker",
            ":" + name + "_windows_x86_64",
            ":" + name + "_windows_x86_64_linker",
        ],
    )
