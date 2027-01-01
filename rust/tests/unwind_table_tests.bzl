"""Analysis tests for the unwind table flags the Rust toolchain passes per target platform."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform.bzl", "PLATFORM_LABELS")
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

def _make(platform, sync, exec_sync, config_settings = {}, **kwargs):
    def _check(env, target):
        info = target[_FlagsInfo]
        asserts.equals(env, sync, _NO_UNWIND_TABLES in info.target, "%s in the %s rustc flags %s" % (_NO_UNWIND_TABLES, platform, info.target))
        asserts.equals(env, exec_sync, _NO_UNWIND_TABLES in info.exec, "%s in the %s exec rustc flags %s" % (_NO_UNWIND_TABLES, platform, info.exec))
        tool = target[_ExecFlagsInfo]
        asserts.equals(env, tool.triple == "aarch64-apple-darwin", _NO_UNWIND_TABLES in tool.exec, "%s in the rustc flags %s of %s tools of %s targets" % (_NO_UNWIND_TABLES, tool.exec, tool.triple, platform))

    return platform_target_test(
        _check,
        config_settings = {"//command_line_option:platforms": str(PLATFORM_LABELS[platform])} | config_settings,
        **kwargs,
    )

def _make_ios(platform):
    # Why: no build tool runs on iOS, so only its target flags matter. Its C++ toolchain, which the Rust one needs, runs on macOS only.
    return _make(
        platform,
        sync = True,
        exec_sync = False,
        config_settings = {
            "//command_line_option:extra_execution_platforms": [str(PLATFORM_LABELS["macos_arm64"])],
            "//command_line_option:xcode_version_config": str(Label("//apple/private/provisioning:managed_xcodes")),
        },
        cross_tests = True,
    )

_ios_arm64_test = _make_ios("ios_arm64")
_ios_sim_arm64_test = _make_ios("ios_sim_arm64")
_linux_arm64_test = _make("linux_arm64", sync = False, exec_sync = False)
_macos_arm64_test = _make("macos_arm64", sync = True, exec_sync = True)

def unwind_table_tests(name, size = "small"):
    """Checks that Rust crates build without async unwind tables when they run on AArch64 Apple platforms, and only then."""
    probe = name + "_probe"
    _flags_probe(name = probe + "_tool")
    _flags_probe(name = probe, tool = ":" + probe + "_tool")
    tests = []
    ios_compatible_with = cross_tests_compatible_with(host = "macos_arm64")
    for platform, test, compatible_with in [
        ("ios_arm64", _ios_arm64_test, ios_compatible_with),
        ("ios_sim_arm64", _ios_sim_arm64_test, ios_compatible_with),
        ("linux_arm64", _linux_arm64_test, []),
        ("macos_arm64", _macos_arm64_test, []),
    ]:
        test(name = name + "_" + platform, target_compatible_with = compatible_with, target_under_test = ":" + probe, size = size)
        tests.append(":" + name + "_" + platform)
    native.test_suite(name = name, tests = tests)
