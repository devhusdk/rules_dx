"""Analysis tests for the unwind table flags the Rust toolchain passes per target platform."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")

_RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
_NO_UNWIND_TABLES = "-Cforce-unwind-tables=no"

_FlagsInfo = provider(doc = "The target and exec rustc flags of the resolved Rust toolchain.", fields = ["exec", "target"])

def _probe_impl(ctx):
    toolchain = ctx.toolchains[_RUST_TOOLCHAIN_TYPE]
    return [_FlagsInfo(exec = toolchain.extra_exec_rustc_flags, target = toolchain.extra_rustc_flags)]

_flags_probe = rule(
    implementation = _probe_impl,
    toolchains = [_RUST_TOOLCHAIN_TYPE],
)

def _make(platform, sync):
    def _check(env, target):
        info = target[_FlagsInfo]
        asserts.equals(env, sync, _NO_UNWIND_TABLES in info.target, "%s in the %s rustc flags %s" % (_NO_UNWIND_TABLES, platform, info.target))
        asserts.equals(env, sync, _NO_UNWIND_TABLES in info.exec, "%s in the %s exec rustc flags %s" % (_NO_UNWIND_TABLES, platform, info.exec))

    return platform_target_test(
        _check,
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_linux_arm64_test = _make("linux_arm64", False)
_macos_arm64_test = _make("macos_arm64", True)
_macos_x86_64_test = _make("macos_x86_64", False)

def unwind_table_tests(name, size = "small"):
    """Checks that only AArch64 Apple targets build Rust without async unwind tables, which their compact unwind cannot encode."""
    probe = name + "_probe"
    _flags_probe(name = probe)
    tests = []
    for platform, test in [
        ("linux_arm64", _linux_arm64_test),
        ("macos_arm64", _macos_arm64_test),
        ("macos_x86_64", _macos_x86_64_test),
    ]:
        test(name = name + "_" + platform, target_under_test = ":" + probe, size = size)
        tests.append(":" + name + "_" + platform)
    native.test_suite(name = name, tests = tests)
