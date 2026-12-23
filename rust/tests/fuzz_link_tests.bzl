"""Analysis tests for the link flags and platform support of rust_fuzz_test."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:cells.bzl", "unsupported")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core/testing:gate_test.bzl", "gate_probe", "gate_test_rule")
load("//rust/private:defs.bzl", "FUZZ_COMPATIBLE_WITH")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility(["//rust/tests/fixtures/fuzz"])

_ASAN = str(Label("@llvm//config:asan"))
_SUBSYSTEM = "-Clink-arg=/SUBSYSTEM:CONSOLE"

def _rustc_args(env):
    return [
        arg
        for action in actions_with_mnemonic(env, "Rustc")
        for arg in action.argv
    ]

def _subsystem_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.true(env, _SUBSYSTEM in _rustc_args(env), "want " + _SUBSYSTEM + " on the fuzz binary")
    return analysistest.end(env)

def _platform(name):
    return {"//command_line_option:platforms": str(Label("//tools/platforms:" + name))}

_windows_subsystem_test = platform_analysistest(_subsystem_impl, config_settings = _platform("windows_x86_64"))

_linux_test = gate_test_rule(_platform("linux_x86_64") | {_ASAN: False})
_linux_asan_test = gate_test_rule(_platform("linux_x86_64") | {_ASAN: True})
_windows_x86_64_test = gate_test_rule(_platform("windows_x86_64") | {_ASAN: False})
_windows_arm64_test = gate_test_rule(_platform("windows_arm64") | {_ASAN: False})
_windows_arm64_asan_test = gate_test_rule(_platform("windows_arm64") | {_ASAN: True})

def fuzz_link_tests(name, fuzz_target):
    """Checks rust_fuzz_test links as a console program on Windows x86_64 and which reason its program gives where it cannot build."""
    probe = name + "_probe"
    gate_probe(name = probe, gate = FUZZ_COMPATIBLE_WITH, tags = ["manual"])
    _windows_subsystem_test(name = name + "_windows_subsystem", size = "small", target_under_test = fuzz_target)
    _linux_test(name = name + "_linux", target_under_test = ":" + probe, expected = unsupported("rust_fuzz_without_asan"))
    _linux_asan_test(name = name + "_linux_asan", target_under_test = ":" + probe, expected = [])
    _windows_x86_64_test(name = name + "_windows_x86_64", target_under_test = ":" + probe, expected = [])
    _windows_arm64_test(name = name + "_windows_arm64", target_under_test = ":" + probe, expected = unsupported("rust_fuzz"))
    _windows_arm64_asan_test(name = name + "_windows_arm64_asan", target_under_test = ":" + probe, expected = unsupported("rust_fuzz"))
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_windows_subsystem",
            ":" + name + "_linux",
            ":" + name + "_linux_asan",
            ":" + name + "_windows_x86_64",
            ":" + name + "_windows_arm64",
            ":" + name + "_windows_arm64_asan",
        ],
    )
