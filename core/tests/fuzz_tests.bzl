"""Analysis tests of the sanitizer settings `dx_fuzz_binary_select` picks per platform and of the DLLs next to a fuzz binary."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:fuzz.bzl", "DxFuzzBinaryInfo", "dx_fuzz_binary", "dx_fuzz_binary_select")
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

def _dlls_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[DefaultInfo]
    directory = info.files_to_run.executable.dirname
    found = [file.dirname for file in info.default_runfiles.files.to_list() if file.basename == ctx.attr.dll]
    asserts.true(env, directory in found, "want {} in {}, found it in {}".format(ctx.attr.dll, directory, found))
    return analysistest.end(env)

_dlls_test = analysistest.make(_dlls_impl, attrs = {"dll": attr.string(mandatory = True)})

def fuzz_binary_tests(name):
    """Declares the dx_fuzz_binary_select platform tests."""
    stub_target(name = name + "_stub", testonly = True)
    dx_fuzz_binary_select(name = name + "_subject", binary = ":" + name + "_stub")
    _windows_test(name = name + "_windows_test", size = "small", target_under_test = ":" + name + "_subject", want_asan = False, want_fuzzer = False)
    _linux_test(name = name + "_linux_test", size = "small", target_under_test = ":" + name + "_subject", want_asan = True, want_fuzzer = True)
    stub_target(name = name + "_dll", testonly = True, out = "sanitizer.dll")
    dx_fuzz_binary(name = name + "_with_dll", testonly = True, binary = ":" + name + "_stub", runtime_dlls = [":" + name + "_dll"])
    _dlls_test(name = name + "_dlls_test", size = "small", target_under_test = ":" + name + "_with_dll", dll = "sanitizer.dll")
    native.test_suite(name = name, tests = [":" + name + "_windows_test", ":" + name + "_linux_test", ":" + name + "_dlls_test"])
