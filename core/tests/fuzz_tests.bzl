"""Analysis tests proving the sanitizer settings `dx_fuzz_binary_select` picks per platform."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:fuzz.bzl", "DxFuzzBinaryInfo", "dx_fuzz_binary_select")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//tools/testing:stub_target.bzl", "stub_target")

visibility("private")

def _settings_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[DxFuzzBinaryInfo]
    asserts.equals(env, ctx.attr.want_asan, info.asan)
    asserts.equals(env, ctx.attr.want_fuzzer, info.fuzzer)
    return analysistest.end(env)

_attrs = {"want_asan": attr.bool(), "want_fuzzer": attr.bool()}

_windows_test = platform_analysistest(
    _settings_impl,
    attrs = _attrs,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64_no_msvc"))},
)
_linux_test = platform_analysistest(
    _settings_impl,
    attrs = _attrs,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64"))},
)

def fuzz_binary_tests(name):
    """Declares the dx_fuzz_binary_select platform tests."""
    stub_target(name = name + "_stub", testonly = True)
    dx_fuzz_binary_select(name = name + "_subject", binary = ":" + name + "_stub")
    _windows_test(name = name + "_windows_test", size = "small", target_under_test = ":" + name + "_subject", want_asan = False, want_fuzzer = False)
    _linux_test(name = name + "_linux_test", size = "small", target_under_test = ":" + name + "_subject", want_asan = True, want_fuzzer = True)
    native.test_suite(name = name, tests = [":" + name + "_windows_test", ":" + name + "_linux_test"])
