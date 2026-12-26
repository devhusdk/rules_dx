"""Analysis tests that cgo rejects C++ toolchains and platforms it cannot use."""

load("@bazel_skylib//lib:dicts.bzl", "dicts")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core/platforms:limits.bzl", "LIMITS")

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

_DEFAULT_MESSAGE = LIMITS["go_cgo"]["reason"]

_PROBE = {str(Label("//go/tests/fixtures/cgo:unsupported_probe")): True}

def _make(case):
    return failure_test_rule(dicts.add(_PROBE, {
        "//command_line_option:extra_toolchains": [str(Label(_CASES[case][0]))],
    }))

_clang_cl_test = _make("clang_cl")
_clang_msvc_test = _make("clang_msvc")
_msvc_cl_test = _make("msvc_cl")

_default_windows_test = failure_test_rule(dicts.add(_PROBE, {
    "//command_line_option:platforms": [str(Label("//tools/platforms:windows_x86_64_no_msvc"))],
}))

_wasm_test = failure_test_rule(dicts.add(_PROBE, {
    "//command_line_option:platforms": [str(Label("//go/tests/fixtures/cgo:wasip1"))],
}))

_windows_arm64_test = failure_test_rule(dicts.add(_PROBE, {
    "//command_line_option:platforms": [str(Label("//tools/platforms:windows_arm64"))],
}))

_RULES = {
    "clang_cl": _clang_cl_test,
    "clang_msvc": _clang_msvc_test,
    "msvc_cl": _msvc_cl_test,
}

def cgo_unsupported_toolchain_tests(name, target_under_test):
    """Checks that cgo fails analysis on MSVC-driver and MSVC-ABI toolchains and on WebAssembly."""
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
    test = name + "_default_windows"
    _default_windows_test(
        name = test,
        expected_failure_substring = _DEFAULT_MESSAGE,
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
    test = name + "_wasm"
    _wasm_test(
        name = test,
        expected_failure_substring = "Go cannot use cgo on WebAssembly",
        size = "small",
        target_under_test = target_under_test,
    )
    tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
