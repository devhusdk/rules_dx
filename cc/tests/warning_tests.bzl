"""Tests that the copts of a C or C++ target turn off one warning with each compiler."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("//cc:defs.bzl", "cc_library")
load("//cc/private:warning_copts.bzl", "warning_flags")
load("//cc/private/toolchain:select.bzl", "cc_toolchain_files")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_SOURCES = "//cc/tests/fixtures/warnings:"
_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]
_NO_CAST = ["-Wno-old-style-cast"]
_NO_PROTOTYPE = ["-Wno-missing-declarations", "-Wno-missing-prototypes"]
_UNRELATED = ["-DDX_UNRELATED"]
_INCLUDE_ONCE = select({
    "@rules_cc//cc/compiler:clang-cl": ["/FI", "$(execpath %sonce.h)" % _SOURCES],
    "//conditions:default": ["-include", "$(execpath %sonce.h)" % _SOURCES],
})

_FAILING = {
    "cast": ("cast.cc", None, "use of old-style cast"),
    "cast_unrelated": ("cast.cc", _UNRELATED, "use of old-style cast"),
    "prototype": ("prototype.c", None, "no previous prototype"),
    "prototype_unrelated": ("prototype.c", _UNRELATED, "no previous prototype"),
    "unused_c": ("warn.c", _NO_PROTOTYPE, "unused variable"),
    "unused_cc": ("unused.cc", select({"//conditions:default": _NO_CAST}), "unused variable"),
}

_BUILDING = {
    "cast_list": ("cast.cc", _NO_CAST),
    "cast_one_string": ("cast.cc", [" ".join(_UNRELATED + _NO_CAST)]),
    "cast_select": ("cast.cc", select({"//conditions:default": _NO_CAST})),
    "include_once_c": ("once.c", _INCLUDE_ONCE),
    "include_once_cc": ("once.cc", select({"//conditions:default": _NO_CAST}) + _INCLUDE_ONCE),
    "prototype_select": ("prototype.c", select({"//conditions:default": _NO_PROTOTYPE})),
}

_COMPILERS = {
    "clang": struct(compiler = "llvm", platforms = [], target_compatible_with = []),
    "clang_cl": struct(compiler = "llvm", platforms = ["//tools/platforms:windows_x86_64"], target_compatible_with = cross_tests_compatible_with(host = "windows_x86_64")),
    "gcc": struct(compiler = "gcc", platforms = [], target_compatible_with = platform_constraints("linux_x86_64")),
}

_FLAGS = {
    "a forwarded argument is no warning": (["-Wl,-s", "-Wp,-DX"], {}, "", []),
    "a level of cl is no warning": (["-W4", "-WX"], {}, "", []),
    "a make variable expands": (["$(RELAX)"], {"RELAX": "-O2 -Wno-shadow"}, "", ["-Wno-shadow"]),
    "one prefix is added": (["-Wno-shadow", "/clang:-Wno-undef"], {}, "/clang:", ["/clang:-Wno-shadow", "/clang:-Wno-undef"]),
}

def cc_warning_tests(name):
    """Builds each source of _BUILDING and checks the message of each of _FAILING, with every compiler of _COMPILERS."""
    starlark_test(
        name = name + "_flags_test",
        size = "small",
        mode = "load",
        checks = [
            expect_equal(case, warning_flags(copts, variables, prefix), flags)
            for case, (copts, variables, prefix, flags) in _FLAGS.items()
        ],
    )
    for case, (src, copts, _) in _FAILING.items():
        cc_library(name = "%s_%s" % (name, case), srcs = [_SOURCES + src], copts = copts, tags = _TAGS)
    for case, (src, copts) in _BUILDING.items():
        cc_library(name = "%s_%s" % (name, case), srcs = [_SOURCES + src], additional_compiler_inputs = [_SOURCES + "once.h"], copts = copts, tags = _TAGS)
    for key, compiler in _COMPILERS.items():
        compile_failures_test(
            name = "%s_%s_fail_test" % (name, key),
            cases = {":%s_%s" % (name, case): ("CppCompile", message) for case, (_, _, message) in _FAILING.items()},
            compiler = compiler.compiler,
            platforms = compiler.platforms,
            target_compatible_with = compiler.target_compatible_with,
        )
        cc_toolchain_files(
            name = "%s_%s_files" % (name, key),
            testonly = True,
            srcs = [":%s_%s" % (name, case) for case in _BUILDING],
            compiler = compiler.compiler,
            platforms = compiler.platforms,
            tags = ["manual"],
            target_compatible_with = compiler.target_compatible_with,
        )
        build_test(
            name = "%s_%s_build_test" % (name, key),
            size = "small",
            targets = ["%s_%s_files" % (name, key)],
        )
