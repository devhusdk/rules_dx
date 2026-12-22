"""Analysis tests for the Rust quality aspects on a platform with and one without a Rust toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest", "platform_target_test")
load("//core/testing:source_free_subject.bzl", "source_free_subject")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect")
load("//rust/private/toolchain:bindings.bzl", "rust_toolchain_toolchains", "rust_toolchain_tools")

visibility("private")

_RUSTFMT_TOOLCHAIN_TYPE = "@rules_rust//rust/rustfmt:toolchain_type"

_RustfmtInfo = provider(doc = "Whether a rustfmt toolchain resolved for the target platform.", fields = ["resolved"])

def _probe_impl(ctx):
    return [_RustfmtInfo(resolved = ctx.toolchains[_RUSTFMT_TOOLCHAIN_TYPE] != None)]

_rustfmt_probe = rule(
    implementation = _probe_impl,
    attrs = {"subject": attr.label(aspects = [real_rust_format_aspect])},
    toolchains = [config_common.toolchain_type(_RUSTFMT_TOOLCHAIN_TYPE, mandatory = False)],
)

def _tools_probe_impl(ctx):
    rust_toolchain_tools(ctx)
    return []

_tools_probe = rule(
    implementation = _tools_probe_impl,
    toolchains = rust_toolchain_toolchains(mandatory = False),
)

def _missing_tools_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "no @rules_rust//rust:toolchain_type resolves for the target platform")
    return analysistest.end(env)

_missing_tools_test = platform_analysistest(
    _missing_tools_impl,
    expect_failure = True,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64_no_msvc"))},
)

def _make(platform):
    def _impl(env, target):
        info = target[_RustfmtInfo]
        asserts.true(env, info.resolved, "rustfmt resolves for " + platform)

    return platform_target_test(
        _impl,
        config_settings = {"//command_line_option:platforms": str(Label(platform))},
    )

_linux_x86_64_test = _make("//tools/platforms:linux_x86_64")
_linux_riscv64_test = _make("//tools/platforms:linux_riscv64")

def rustfmt_platform_tests(name, size):
    """Declares the format aspect tests for linux_x86_64 and linux_riscv64 and the missing-toolchain test for windows_x86_64_no_msvc."""
    source_free_subject(name = name + "_subject")
    _rustfmt_probe(name = name + "_probe", subject = ":" + name + "_subject")
    _linux_x86_64_test(name = name + "_linux_x86_64_test", size = size, target_under_test = ":" + name + "_probe")
    _linux_riscv64_test(name = name + "_linux_riscv64_test", size = size, target_under_test = ":" + name + "_probe")
    _tools_probe(name = name + "_tools_probe")
    _missing_tools_test(name = name + "_missing_tools_test", size = size, target_under_test = ":" + name + "_tools_probe")
    native.test_suite(name = name, tests = [name + "_linux_x86_64_test", name + "_linux_riscv64_test", name + "_missing_tools_test"])
