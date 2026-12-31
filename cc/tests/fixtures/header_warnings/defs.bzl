"""Tests which warnings in a header fail the targets that include it."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cc:defs.bzl", "cc_library")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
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

_RELAXED_HDRS = ["relaxed/include/legacy/legacy.h", "relaxed/include/legacy/nested.h"]
_RELAXED_INCLUDES = {"hdrs": _RELAXED_HDRS, "includes": ["relaxed/include"]}
_SYSTEM = {"features": ["system_include_paths"]}

_LIBRARIES = {
    "pragma": {"hdrs": ["pragma_other.h", "pragma_warning.h"]},
    "relaxed": _RELAXED_INCLUDES | _SYSTEM,
    "relaxed_stripped": {"hdrs": _RELAXED_HDRS, "strip_include_prefix": "relaxed/include"} | _SYSTEM,
    "strict": _RELAXED_INCLUDES,
}

_BUILDING = {
    "pragma_full": ("pragma_full.cc", "pragma"),
    "relaxed_angle": ("relaxed_angle.cc", "relaxed"),
    "relaxed_quoted": ("relaxed_quoted.cc", "relaxed"),
    "relaxed_stripped_angle": ("relaxed_angle.cc", "relaxed_stripped"),
}

_FAILING = {
    "pragma_other": ("pragma_other.cc", "pragma", "unused parameter 'other'"),
    "relaxed_full": ("relaxed_full.cc", "relaxed", "unused variable 'unused'"),
    "relaxed_own": ("relaxed_own.cc", "relaxed", "unused variable 'own_unused'"),
    "strict_angle": ("relaxed_angle.cc", "strict", "unused variable 'unused'"),
    "strict_quoted": ("relaxed_quoted.cc", "strict", "unused variable 'unused'"),
}

_WINDOWS = str(Label("//tools/platforms:windows_x86_64"))

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

_android_srcs = configured_srcs_rule({"//command_line_option:platforms": str(Label("//android:arm64-v8a"))})
_clang_cl_srcs = configured_srcs_rule({_TARGET_COMPILER: "llvm", "//command_line_option:platforms": _WINDOWS})
_gcc_srcs = configured_srcs_rule({_TARGET_COMPILER: "gcc"})
_llvm_srcs = configured_srcs_rule({_TARGET_COMPILER: "llvm"})

# Why: the Android NDK has no linux_arm64 host build, see android/lang.json, and the hermetic GCC toolchain ships only for Linux.
_TOOLCHAINS = {
    "android": (_android_srcs, except_on(["//core/env:linux_arm64"])),
    "gcc": (_gcc_srcs, _LINUX),
    "llvm": (_llvm_srcs, None),
}

# Why: clang_cl fetches the Windows toolchain, which only --config=ci does on other hosts.
_COMPILERS = {
    "clang_cl": struct(compiler = "llvm", configured = _clang_cl_srcs, platforms = [_WINDOWS], target_compatible_with = cross_tests_compatible_with(host = "windows_x86_64")),
    "gcc": struct(compiler = "gcc", configured = _gcc_srcs, platforms = [], target_compatible_with = _LINUX),
    "llvm": struct(compiler = "llvm", configured = _llvm_srcs, platforms = [], target_compatible_with = None),
}

def _build_tests(name, configured, srcs, compatible):
    configured(
        name = name,
        testonly = True,
        srcs = srcs,
        tags = ["manual"],
    )
    build_test(
        name = name + "_test",
        size = "small",
        target_compatible_with = compatible,
        targets = [name],
    )

def header_warning_tests(name):
    """Checks that a warning in an external, system or pragma-guarded header passes, and that any other one fails, with each compiler."""
    cc_library(name = "own", srcs = ["own.cc"], hdrs = ["own_warning.h"], additional_compiler_inputs = ["own_warning.h"], tags = _TAGS)
    for case, dep in _EXTERNAL.items():
        cc_library(name = case, srcs = [case + ".cc"], tags = _TAGS, deps = [dep])
    for library, attrs in _LIBRARIES.items():
        cc_library(name = library, tags = _TAGS, **attrs)
    for case, (src, library) in _BUILDING.items():
        cc_library(name = case, srcs = [src], tags = _TAGS, visibility = ["//cc/tests/msvc_x86_64:__pkg__"], deps = [library])
    for case, (src, library, _) in _FAILING.items():
        cc_library(name = case, srcs = [src], additional_compiler_inputs = _LIBRARIES[library]["hdrs"], tags = _TAGS, deps = [library])
    for key, compiler in _COMPILERS.items():
        compile_failures_test(
            name = "%s_%s_fail_test" % (name, key),
            cases = {":own": ("CppCompile", "error: unused variable 'unused'")} | {":" + case: ("CppCompile", message) for case, (_, _, message) in _FAILING.items()},
            compiler = compiler.compiler,
            platforms = compiler.platforms,
            target_compatible_with = compiler.target_compatible_with,
        )
        _build_tests("%s_%s_relaxed" % (name, key), compiler.configured, _BUILDING.keys(), compiler.target_compatible_with)
    for toolchain, (configured, compatible) in _TOOLCHAINS.items():
        _build_tests("%s_%s_external" % (name, toolchain), configured, _EXTERNAL.keys(), compatible)
