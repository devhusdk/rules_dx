"""Analysis tests for the Rust link flags and linker the Windows cross targets resolve to."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//rust/private:defs.bzl", "CLANG_CL_LINK_FLAGS", "rust_libstdcxx_upstream")

_COMPILER = str(Label("//cc:compiler"))
_LINKER_PREFERENCE = str(Label("@rules_rust//rust/settings:toolchain_linker_preference"))
_RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
_MSVCSTL_PLATFORM = "windows_x86_64_msvcstl"

_FlagsInfo = provider(doc = "The rustc flags the Rust upstream link selects resolved to.", fields = ["flags"])

def _probe_impl(ctx):
    return [_FlagsInfo(flags = ctx.attr.rustc_flags)]

_flags_probe = rule(
    implementation = _probe_impl,
    attrs = {"rustc_flags": attr.string_list()},
)

def _libcxx_impl(ctx):
    env = analysistest.begin(ctx)
    flags = analysistest.target_under_test(env)[_FlagsInfo].flags
    for flag in CLANG_CL_LINK_FLAGS:
        asserts.equals(env, ctx.attr.libcxx, flag in flags, "%s in %s" % (flag, flags))
    return analysistest.end(env)

def _make(platform):
    return platform_analysistest(
        _libcxx_impl,
        attrs = {"libcxx": attr.bool(mandatory = True)},
        config_settings = {
            "//command_line_option:platforms": platform,
            _COMPILER: "llvm",
        },
    )

_windows_arm64_test = _make(str(Label("//tools/platforms:windows_arm64")))
_windows_x86_64_test = _make(str(Label("//tools/platforms:windows_x86_64")))
_windows_x86_64_msvcstl_test = _make(str(Label("//rust/tests:" + _MSVCSTL_PLATFORM)))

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
    """Checks the clang-cl libc++ link flags per C++ stdlib and the rust-lld linker on Windows cross platforms."""
    probe = name + "_probe"
    _flags_probe(
        name = probe,
        rustc_flags = rust_libstdcxx_upstream({}, link = True)["rustc_flags"],
    )
    native.platform(
        name = _MSVCSTL_PLATFORM,
        constraint_values = ["@llvm//constraints/cxxstdlib:msvcstl"],
        parents = [Label("//tools/platforms:windows_x86_64")],
    )
    _windows_arm64_test(name = name + "_windows_arm64", target_under_test = ":" + probe, libcxx = True, size = size)
    _windows_x86_64_test(name = name + "_windows_x86_64", target_under_test = ":" + probe, libcxx = True, size = size)
    _windows_x86_64_msvcstl_test(name = name + "_windows_x86_64_msvcstl", target_under_test = ":" + probe, libcxx = False, size = size)
    linker_probe = name + "_linker_probe"
    _linker_probe(name = linker_probe)
    _windows_arm64_linker_test(name = name + "_windows_arm64_linker", target_under_test = ":" + linker_probe, size = size)
    _windows_x86_64_linker_test(name = name + "_windows_x86_64_linker", target_under_test = ":" + linker_probe, size = size)
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_windows_arm64",
            ":" + name + "_windows_arm64_linker",
            ":" + name + "_windows_x86_64",
            ":" + name + "_windows_x86_64_linker",
            ":" + name + "_windows_x86_64_msvcstl",
        ],
    )
