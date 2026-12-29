"""Checks that coverage compile flags reach only targets that match --instrumentation_filter, and coverage link flags every link."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

_COMPILE_FLAGS = {
    "gcc": ["-fprofile-arcs", "-ftest-coverage"],
    "llvm": ["-fprofile-instr-generate", "-fcoverage-mapping"],
}

_LINK_FLAGS = {
    "gcc": ["--coverage"],
    "llvm": ["-fprofile-instr-generate"],
}

_PLATFORMS = {
    "linux": str(Label("//tools/platforms:linux_x86_64")),
    "msvc": str(Label("//tools/platforms:windows_x86_64")),
}

_FILTERS = {
    "instrumented": "^//patches/llvm/tests:coverage_(main_upstream|shared|library_upstream)$",
    "not_instrumented": "-.*",
}

def _check(env, actions, format, instrumented):
    compiles = [action for action in actions if action.mnemonic == "CppCompile"]
    links = [action for action in actions if action.mnemonic == "CppLink"]
    asserts.true(env, len(compiles) > 0, "no compile action")
    asserts.true(env, len(links) > 0, "no link action")
    for action in compiles:
        for flag in _COMPILE_FLAGS[format]:
            asserts.equals(env, instrumented, flag in action.argv, "%s in compile: %s" % (flag, action.argv))
    for action in links:
        for flag in _LINK_FLAGS[format]:
            asserts.true(env, flag in action.argv, "%s not in link: %s" % (flag, action.argv))

def _make(platform, format, filter):
    def check(env, actions):
        _check(env, actions, format, filter == "instrumented")

    return platform_actions_test(
        check,
        config_settings = {
            "//command_line_option:collect_code_coverage": True,
            "//command_line_option:experimental_use_llvm_covmap": format == "llvm",
            "//command_line_option:instrumentation_filter": _FILTERS[filter],
            "//command_line_option:platforms": [_PLATFORMS[platform]],
        },
    )

linux_gcc_instrumented_test = _make("linux", "gcc", "instrumented")
linux_gcc_not_instrumented_test = _make("linux", "gcc", "not_instrumented")
linux_llvm_instrumented_test = _make("linux", "llvm", "instrumented")
linux_llvm_not_instrumented_test = _make("linux", "llvm", "not_instrumented")
msvc_llvm_instrumented_test = _make("msvc", "llvm", "instrumented")
msvc_llvm_not_instrumented_test = _make("msvc", "llvm", "not_instrumented")
linux_gcc_shared_instrumented_test = _make("linux", "gcc", "instrumented")
linux_gcc_shared_not_instrumented_test = _make("linux", "gcc", "not_instrumented")
linux_llvm_shared_instrumented_test = _make("linux", "llvm", "instrumented")
linux_llvm_shared_not_instrumented_test = _make("linux", "llvm", "not_instrumented")
msvc_llvm_shared_instrumented_test = _make("msvc", "llvm", "instrumented")
msvc_llvm_shared_not_instrumented_test = _make("msvc", "llvm", "not_instrumented")
linux_gcc_library_instrumented_test = _make("linux", "gcc", "instrumented")
linux_gcc_library_not_instrumented_test = _make("linux", "gcc", "not_instrumented")
linux_llvm_library_instrumented_test = _make("linux", "llvm", "instrumented")
linux_llvm_library_not_instrumented_test = _make("linux", "llvm", "not_instrumented")
msvc_llvm_library_instrumented_test = _make("msvc", "llvm", "instrumented")
msvc_llvm_library_not_instrumented_test = _make("msvc", "llvm", "not_instrumented")
