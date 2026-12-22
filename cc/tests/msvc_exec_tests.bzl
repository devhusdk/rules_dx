"""Analysis tests for the MSVC gate that follows the registered Windows execution platforms."""

load("//cc/private/toolchain/msvc:exec.bzl", "MSVC_EXEC_ONLY")
load("//core:cells.bzl", "unsupported")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")

visibility("private")

def _make(exec_platform):
    return gate_test_rule({
        "//command_line_option:extra_execution_platforms": [str(Label("//tools/platforms:" + exec_platform))],
        "//command_line_option:host_platform": str(Label("//tools/platforms:linux_riscv64")),
        "//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64")),
    })

_windows_exec_test = _make("windows_x86_64_no_msvc")
_linux_exec_test = _make("linux_riscv64")

def msvc_exec_tests(name):
    """Declares the MSVC gate tests with and without a Windows execution platform."""
    probe = name + "_probe"
    gate_probe(name = probe, gate = MSVC_EXEC_ONLY, tags = ["manual"])
    _windows_exec_test(name = name + "_windows_exec", target_under_test = ":" + probe, expected = [], size = "small")
    _linux_exec_test(name = name + "_linux_exec", target_under_test = ":" + probe, expected = unsupported("cc_msvc"), size = "small")
    native.test_suite(name = name, tests = [":" + name + "_windows_exec", ":" + name + "_linux_exec"])
