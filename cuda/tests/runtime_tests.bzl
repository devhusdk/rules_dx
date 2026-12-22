"""Analysis tests that the CUDA runtime the preset selects links nothing on a platform without CUDA."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:platform_analysistest.bzl", "platform_target_test")

visibility("private")

def _no_libraries(env, target):
    libraries = [library for linker_input in target[CcInfo].linking_context.linker_inputs.to_list() for library in linker_input.libraries]
    asserts.equals(env, [], libraries, "the CUDA runtime links libraries on a platform without CUDA")

def _make(platform):
    return platform_target_test(
        _no_libraries,
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_macos_arm64_test = _make("macos_arm64")
_macos_x86_64_test = _make("macos_x86_64")

def cuda_runtime_tests(name):
    """Checks that //config:cuda_runtime analyzes to an empty runtime on each macOS platform."""
    _macos_arm64_test(name = name + "_macos_arm64", target_under_test = "//config:cuda_runtime", size = "small")
    _macos_x86_64_test(name = name + "_macos_x86_64", target_under_test = "//config:cuda_runtime", size = "small")
    native.test_suite(name = name, tests = [":" + name + "_macos_arm64", ":" + name + "_macos_x86_64"])
