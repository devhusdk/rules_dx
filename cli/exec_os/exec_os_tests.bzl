"""Analysis tests for exec_os."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load(":defs.bzl", "ExecOsInfo")

visibility("private")

def _windows_impl(env, target):
    asserts.true(env, target[ExecOsInfo].windows)

def _default_impl(env, target):
    asserts.false(env, target[ExecOsInfo].windows)

_windows_test = platform_target_test(
    _windows_impl,
    config_settings = {"//command_line_option:platforms": [str(Label(":windows_x64"))]},
)
_default_test = platform_target_test(
    _default_impl,
    config_settings = {"//command_line_option:platforms": [str(Label(":linux_x64"))]},
)

def exec_os_tests(name):
    """Declares the exec_os analysis tests."""
    tests = [name + "_windows", name + "_default"]
    _windows_test(name = tests[0], size = "small", target_under_test = ":exec_os")
    _default_test(name = tests[1], size = "small", target_under_test = ":exec_os")
    native.test_suite(name = name, tests = tests)
