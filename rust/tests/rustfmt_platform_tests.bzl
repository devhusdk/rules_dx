"""Analysis tests for the Rust quality aspects on a platform with and one without a Rust toolchain."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect")
load("//rust/private/toolchain:bindings.bzl", "rust_toolchain_toolchains", "rust_toolchain_tools")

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
    toolchains = [config_common.toolchain_type(toolchain, mandatory = False) for toolchain in rust_toolchain_toolchains()],
)

def _missing_tools_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "no @rules_rust//rust/clippy:toolchain_type resolves for the target platform")
    return analysistest.end(env)

_missing_tools_test = analysistest.make(
    _missing_tools_impl,
    expect_failure = True,
    config_settings = {"//command_line_option:platforms": str(Label("//appimage:linux_riscv64"))},
)

def _make(platform, resolved):
    def _impl(ctx):
        env = analysistest.begin(ctx)
        info = analysistest.target_under_test(env)[_RustfmtInfo]
        if resolved:
            asserts.true(env, info.resolved, "rustfmt resolves for " + platform)
        else:
            asserts.false(env, info.resolved, "rustfmt does not resolve for " + platform)
        return analysistest.end(env)

    return analysistest.make(
        _impl,
        config_settings = {"//command_line_option:platforms": str(Label(platform))},
    )

_linux_x86_64_test = _make("//tools/platforms:linux_x86_64", True)
_linux_riscv64_test = _make("//appimage:linux_riscv64", False)

def rustfmt_platform_tests(name, size):
    """Declares the format aspect and missing-toolchain analysis tests for linux_x86_64 and linux_riscv64."""
    native.filegroup(name = name + "_subject", srcs = [])
    _rustfmt_probe(name = name + "_probe", subject = ":" + name + "_subject", tags = ["manual"])
    _linux_x86_64_test(name = name + "_linux_x86_64_test", size = size, target_under_test = ":" + name + "_probe")
    _linux_riscv64_test(name = name + "_linux_riscv64_test", size = size, target_under_test = ":" + name + "_probe")
    _tools_probe(name = name + "_tools_probe", tags = ["manual"])
    _missing_tools_test(name = name + "_missing_tools_test", size = size, target_under_test = ":" + name + "_tools_probe")
    native.test_suite(name = name, tests = [name + "_linux_x86_64_test", name + "_linux_riscv64_test", name + "_missing_tools_test"])
