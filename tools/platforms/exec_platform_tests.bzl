"""Analysis tests that the Windows preset's execution platforms load, with and without its shell flag, and that toolchain flags analyze on an execution platform the shell does not support."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core:platform_analysistest.bzl", "platform_analysistest")

_SHELL = {"//command_line_option:shell_executable_target": str(Label("//core/msys2:bash"))}

_PRESET = {
    "//command_line_option:extra_execution_platforms": [
        str(Label("//tools/platforms:windows_msvc_host")),
        str(Label("//tools/platforms:host")),
    ],
    "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
}

def _loads_impl(ctx):
    env = analysistest.begin(ctx)
    return analysistest.end(env)

_plain_test = platform_analysistest(_loads_impl, config_settings = _PRESET)

_shell_test = platform_analysistest(_loads_impl, config_settings = _PRESET | _SHELL)

_foreign_exec_test = platform_analysistest(
    _loads_impl,
    config_settings = _SHELL | {
        "//command_line_option:extra_execution_platforms": [str(Label("//tools/platforms:linux_riscv64"))],
        "//command_line_option:host_platform": str(Label("//tools/platforms:linux_riscv64")),
    },
)

def exec_platform_tests(name):
    """Declares tests that targets resolving toolchains analyze on the Windows preset's execution platforms and on one the shell does not support."""
    probe = name + "_probe"
    native.filegroup(name = probe, tags = ["manual"])
    gate = name + "_gate"
    native.filegroup(
        name = gate,
        srcs = select({
            Label("//core/exec:windows_x86_64"): [],
            "//conditions:default": [],
        }),
        tags = ["manual"],
    )
    _plain_test(name = name + "_plain", target_under_test = ":" + probe, size = "small")
    _shell_test(name = name + "_shell", target_under_test = ":" + probe, size = "small")
    _foreign_exec_test(name = name + "_foreign_exec", target_under_test = ":" + gate, size = "small")
    native.test_suite(name = name, tests = [":" + name + "_plain", ":" + name + "_shell", ":" + name + "_foreign_exec"])
