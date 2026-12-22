"""Analysis tests for the unwind table flags the Rust toolchain passes per target platform."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

_RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
_NO_UNWIND_TABLES = "-Cforce-unwind-tables=no"

_FlagsInfo = provider(doc = "The rustc flags and the triple of the resolved Rust toolchain.", fields = ["exec", "target", "triple"])
_ExecFlagsInfo = provider(doc = "The rustc flags and the triple of the Rust toolchain of an exec tool.", fields = ["exec", "triple"])

def _probe_impl(ctx):
    toolchain = ctx.toolchains[_RUST_TOOLCHAIN_TYPE]
    providers = [_FlagsInfo(
        exec = toolchain.extra_exec_rustc_flags,
        target = toolchain.extra_rustc_flags,
        triple = toolchain.target_flag_value,
    )]
    if ctx.attr.tool:
        tool = ctx.attr.tool[_FlagsInfo]
        providers.append(_ExecFlagsInfo(exec = tool.exec, triple = tool.triple))
    return providers

_flags_probe = rule(
    implementation = _probe_impl,
    attrs = {"tool": attr.label(cfg = "exec", doc = "A probe of the toolchain that builds exec tools.")},
    toolchains = [_RUST_TOOLCHAIN_TYPE],
)

def _make(platform, sync):
    def _check(env, target):
        info = target[_FlagsInfo]
        asserts.equals(env, sync, _NO_UNWIND_TABLES in info.target, "%s in the %s rustc flags %s" % (_NO_UNWIND_TABLES, platform, info.target))
        asserts.equals(env, sync, _NO_UNWIND_TABLES in info.exec, "%s in the %s exec rustc flags %s" % (_NO_UNWIND_TABLES, platform, info.exec))
        tool = target[_ExecFlagsInfo]
        asserts.equals(env, tool.triple == "aarch64-apple-darwin", _NO_UNWIND_TABLES in tool.exec, "%s in the rustc flags %s of %s tools of %s targets" % (_NO_UNWIND_TABLES, tool.exec, tool.triple, platform))

    return platform_target_test(
        _check,
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_linux_arm64_test = _make("linux_arm64", False)
_macos_arm64_test = _make("macos_arm64", True)
_macos_x86_64_test = _make("macos_x86_64", False)

def unwind_table_tests(name, size = "small"):
    """Checks that Rust crates build without async unwind tables when they run on AArch64 Apple platforms, and only then."""
    probe = name + "_probe"
    _flags_probe(name = probe + "_tool")
    _flags_probe(name = probe, tool = ":" + probe + "_tool")
    tests = []
    for platform, test in [
        ("linux_arm64", _linux_arm64_test),
        ("macos_arm64", _macos_arm64_test),
        ("macos_x86_64", _macos_x86_64_test),
    ]:
        test(name = name + "_" + platform, target_under_test = ":" + probe, size = size)
        tests.append(":" + name + "_" + platform)
    native.test_suite(name = name, tests = tests)
