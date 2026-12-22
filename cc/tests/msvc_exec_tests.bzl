"""Analysis tests for the MSVC gate that follows the registered Windows execution platforms."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cc/private/toolchain/msvc:exec.bzl", "MSVC_EXEC_ONLY")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility("private")

_GateInfo = provider(doc = "The constraints MSVC_EXEC_ONLY resolved to.", fields = ["labels"])

def _probe_impl(ctx):
    return [_GateInfo(labels = [str(target.label) for target in ctx.attr.gate])]

_gate_probe = rule(
    implementation = _probe_impl,
    attrs = {"gate": attr.label_list()},
)

def _gate_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, analysistest.target_under_test(env)[_GateInfo].labels)
    return analysistest.end(env)

def _make(exec_platform):
    return platform_analysistest(
        _gate_impl,
        attrs = {"expected": attr.string_list()},
        config_settings = {
            "//command_line_option:extra_execution_platforms": [str(Label("//tools/platforms:" + exec_platform))],
            "//command_line_option:host_platform": str(Label("//tools/platforms:linux_riscv64")),
            "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
        },
    )

_windows_exec_test = _make("windows_x86_64_no_msvc")
_linux_exec_test = _make("linux_riscv64")

def msvc_exec_tests(name):
    """Declares the MSVC gate tests with and without a Windows execution platform."""
    probe = name + "_probe"
    _gate_probe(name = probe, gate = MSVC_EXEC_ONLY, tags = ["manual"])
    _windows_exec_test(name = name + "_windows_exec", target_under_test = ":" + probe, expected = [], size = "small")
    _linux_exec_test(name = name + "_linux_exec", target_under_test = ":" + probe, expected = [str(Label("@platforms//:incompatible"))], size = "small")
    native.test_suite(name = name, tests = [":" + name + "_windows_exec", ":" + name + "_linux_exec"])
