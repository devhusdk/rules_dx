"""Analysis tests for the MSVC runtime library a Windows Swift toolchain compiles Swift against."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")

def _libc_check(want):
    def check(env, actions):
        compiles = [action.argv for action in actions if action.mnemonic == "SwiftCompile"]
        asserts.true(env, compiles, "no SwiftCompile action")
        for argv in compiles:
            libcs = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-libc"]
            asserts.equals(env, [want], libcs, "-libc values")

    return check

def _make(features, want):
    return platform_actions_test(_libc_check(want), config_settings = {
        "//command_line_option:extra_toolchains": [str(Label("//swift/tests/windows_linker_inputs:windows_toolchain"))],
        "//command_line_option:features": features,
        "//command_line_option:platforms": [str(Label("//tools/platforms:windows_x86_64"))],
    })

_static_test = _make(["-dynamic_link_msvcrt", "static_link_msvcrt"], "MT")
_dynamic_test = _make([], "MD")

def windows_crt_tests(name, target_under_test, size):
    """Checks that Swift compiles name the MSVC runtime library the C toolchain compiles with."""
    _static_test(name = name + "_static", target_under_test = target_under_test, size = size)
    _dynamic_test(name = name + "_dynamic", target_under_test = target_under_test, size = size)
    native.test_suite(name = name, tests = [":" + name + "_static", ":" + name + "_dynamic"])
