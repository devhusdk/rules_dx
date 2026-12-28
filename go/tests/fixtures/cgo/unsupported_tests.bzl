"""Analysis tests that cgo rejects C++ toolchains and platforms it cannot use."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("@bazel_skylib//lib:unittest.bzl", "analysistest")
load("//core:failure_test.bzl", "failure_test_rule")

visibility("private")

_WINDOWS = "x86_64-pc-windows-msvc"

_CASES = {
    "clang_cl": (
        "//cc/tests/fixtures/external_toolchain:clang_cl_toolchain",
        "The C++ toolchain is clang-cl for " + _WINDOWS + ".",
    ),
    "clang_msvc": (
        "//cc/tests/fixtures/external_toolchain:clang_msvc_toolchain",
        "The C++ toolchain is clang for " + _WINDOWS + ".",
    ),
    "msvc_cl": (
        "//cc/tests/fixtures/external_toolchain:msvc_cl_toolchain",
        "The C++ toolchain is msvc-cl for " + _WINDOWS + ".",
    ),
}

_OPTED_OUT_MESSAGE = "without --@rules_dx//go:windows_cgo=False"

_PROBE = {
    str(Label("//go/tests/fixtures/cgo:unsupported_probe")): True,
    str(Label("//go:windows_cgo")): False,
}

def _make(case):
    return failure_test_rule(dicts.add(_PROBE, {
        "//command_line_option:extra_toolchains": [str(Label(_CASES[case][0]))],
    }))

_clang_cl_test = _make("clang_cl")
_clang_msvc_test = _make("clang_msvc")
_msvc_cl_test = _make("msvc_cl")

_opted_out_windows_test = failure_test_rule(dicts.add(_PROBE, {
    "//command_line_option:platforms": [str(Label("//tools/platforms:windows_x86_64"))],
}))

_wasm_test = failure_test_rule(dicts.add(_PROBE, {
    "//command_line_option:platforms": [str(Label("//go/tests/fixtures/cgo:wasip1"))],
}))

_windows_arm64_test = failure_test_rule(dicts.add(_PROBE, {
    "//command_line_option:platforms": [str(Label("//tools/platforms:windows_arm64"))],
}))

def _builds_impl(ctx):
    return analysistest.end(analysistest.begin(ctx))

def _make_builds(platform):
    return analysistest.make(_builds_impl, config_settings = dicts.add(_PROBE, {
        "//command_line_option:platforms": [str(Label("//tools/platforms:" + platform))],
        str(Label("//go:windows_cgo")): True,
    }))

_windows_x86_64_cgo_test = _make_builds("windows_x86_64")
_windows_arm64_cgo_test = _make_builds("windows_arm64")

_RULES = {
    "clang_cl": _clang_cl_test,
    "clang_msvc": _clang_msvc_test,
    "msvc_cl": _msvc_cl_test,
}

def cgo_unsupported_toolchain_tests(name, target_under_test):
    """Checks that cgo fails analysis on MSVC-driver and MSVC-ABI toolchains and on WebAssembly, and builds for Windows unless //go:windows_cgo is off."""
    tests = []
    for case, (_, message) in _CASES.items():
        test = name + "_" + case
        _RULES[case](
            name = test,
            expected_failure_substring = message,
            size = "small",
            target_under_test = target_under_test,
        )
        tests.append(":" + test)
    test = name + "_opted_out_windows"
    _opted_out_windows_test(
        name = test,
        expected_failure_substring = _OPTED_OUT_MESSAGE,
        size = "small",
        target_under_test = target_under_test,
    )
    tests.append(":" + test)
    test = name + "_windows_arm64"
    _windows_arm64_test(
        name = test,
        expected_failure_substring = "The C++ toolchain is clang-cl for aarch64-pc-windows-msvc.",
        size = "small",
        target_under_test = target_under_test,
    )
    tests.append(":" + test)
    for suffix, rule in [("_windows_x86_64_cgo", _windows_x86_64_cgo_test), ("_windows_arm64_cgo", _windows_arm64_cgo_test)]:
        rule(
            name = name + suffix,
            size = "small",
            target_under_test = target_under_test,
        )
        tests.append(":" + name + suffix)
    test = name + "_wasm"
    _wasm_test(
        name = test,
        expected_failure_substring = "Go cannot use cgo on WebAssembly",
        size = "small",
        target_under_test = target_under_test,
    )
    tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
