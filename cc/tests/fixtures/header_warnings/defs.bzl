"""Tests that a warning in a header fails a target only when the header is in its own repository."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cc:defs.bzl", "cc_library")
load("//core:platform_key.bzl", "except_on", "only_on")
load("//core/testing:configured_srcs.bzl", "configured_srcs_rule")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

# Why: the hermetic GCC toolchain ships only for Linux, see cc/lang.json.
_LINUX = only_on([
    "//core/env:linux_arm64",
    "//core/env:linux_x86_64",
])

_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]

_EXTERNAL = {
    "prefixed": "@cc_parse_headers_external//:prefixed_warning_header",
    "quoted": "@cc_parse_headers_external//:warning_header",
}

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

_android_srcs = configured_srcs_rule({"//command_line_option:platforms": str(Label("//android:arm64-v8a"))})
_gcc_srcs = configured_srcs_rule({_TARGET_COMPILER: "gcc"})
_llvm_srcs = configured_srcs_rule({_TARGET_COMPILER: "llvm"})

# Why: the Android NDK has no linux_arm64 host build, see android/lang.json, and the hermetic GCC toolchain ships only for Linux.
_TOOLCHAINS = {
    "android": (_android_srcs, except_on(["//core/env:linux_arm64"])),
    "gcc": (_gcc_srcs, _LINUX),
    "llvm": (_llvm_srcs, None),
}

def header_warning_tests(name):
    """Checks that a warning in an external header, quoted or under an include prefix, passes on each toolchain, and that one in an own header fails on GCC and LLVM."""
    cc_library(name = "own", srcs = ["own.cc"], hdrs = ["own_warning.h"], additional_compiler_inputs = ["own_warning.h"], tags = _TAGS)
    for case, dep in _EXTERNAL.items():
        cc_library(name = case, srcs = [case + ".cc"], tags = _TAGS, deps = [dep])
    for compiler, compatible in [("gcc", _LINUX), ("llvm", None)]:
        compile_failures_test(
            name = "%s_%s_own_test" % (name, compiler),
            cases = {":own": ("CppCompile", "error: unused variable 'unused'")},
            compiler = compiler,
            target_compatible_with = compatible,
        )
    for toolchain, (configured, compatible) in _TOOLCHAINS.items():
        external = "%s_%s_external" % (name, toolchain)
        configured(
            name = external,
            testonly = True,
            srcs = _EXTERNAL.keys(),
            tags = ["manual"],
        )
        build_test(
            name = external + "_test",
            size = "small",
            target_compatible_with = compatible,
            targets = [external],
        )
