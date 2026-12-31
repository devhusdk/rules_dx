"""Tests that the flags of a C or C++ target win over the warnings dx adds, with each compiler."""

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@bazel_skylib//rules:diff_test.bzl", "diff_test")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//cc:defs.bzl", "cc_library", "cc_objc_library")
load("//cc/private:clang_syntax.bzl", "ClangSyntaxInfo", "clang_syntax_aspect")
load("//cc/private/toolchain:select.bzl", "cc_toolchain_files", "toolchain_transition")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_key.bzl", "platform_constraints")
load("//tools/testing/hermetic:compile_log.bzl", "compile_failures_test")

visibility("private")

_SOURCES = "//cc/tests/fixtures/warnings:"
_TAGS = ["manual", "negative-fixture", "no-lint", "no-typecheck"]
_NO_CAST = ["-Wno-old-style-cast"]
_NO_PROTOTYPE = ["-Wno-missing-declarations", "-Wno-missing-prototypes"]
_NO_CONVERSION = ["-Wno-conversion", "-Wno-float-conversion"]
_UNRELATED = ["-DDX_UNRELATED"]
_FAIL_UNUSED = ["-Werror=unused-variable"]
_FAIL_DEPRECATED = ["-Werror=deprecated-declarations"]
_ONCE = _SOURCES + "once.h"
_INCLUDE_ONCE = select({
    "@rules_cc//cc/compiler:clang-cl": ["/FI", "$(execpath %s)" % _ONCE],
    "//conditions:default": ["-include", "$(execpath %s)" % _ONCE],
})

_FAILING = {
    "cast": ("cast.cc", {}, "use of old-style cast"),
    "cast_in_define": ("cast.cc", {"copts": ["-DDX_FLAGS=\\ " + _NO_CAST[0]]}, "use of old-style cast"),
    "cast_unrelated": ("cast.cc", {"copts": _UNRELATED}, "use of old-style cast"),
    "prototype": ("prototype.c", {}, "no previous prototype"),
    "prototype_unrelated": ("prototype.c", {"copts": _UNRELATED}, "no previous prototype"),
    "unused_c": ("warn.c", {"copts": _NO_PROTOTYPE}, "unused variable"),
    "unused_cc": ("unused.cc", {"copts": select({"//conditions:default": _NO_CAST})}, "unused variable"),
}

_BUILDING = {
    "cast_cxxopts": ("cast.cc", {"cxxopts": _NO_CAST}),
    "cast_cxxopts_after_copts": ("cast.cc", {"copts": ["-Wold-style-cast"], "cxxopts": _NO_CAST}),
    "cast_list": ("cast.cc", {"copts": _NO_CAST}),
    "cast_make_variable": ("cast.cc", {"copts": ["$(DX_RELAX)"], "toolchains": [":warnings_relax"]}),
    "cast_one_string": ("cast.cc", {"copts": [" ".join(_UNRELATED + _NO_CAST)]}),
    "cast_select": ("cast.cc", {"copts": select({"//conditions:default": _NO_CAST})}),
    "include_once_c": ("once.c", {"additional_compiler_inputs": [_ONCE], "copts": _INCLUDE_ONCE}),
    "include_once_cc": ("once.cc", {"additional_compiler_inputs": [_ONCE], "copts": select({"//conditions:default": _NO_CAST}) + _INCLUDE_ONCE}),
    "include_source": ("once.c", {"srcs": [_ONCE], "copts": _INCLUDE_ONCE}),
    "prototype_conlyopts": ("prototype.c", {"conlyopts": _NO_PROTOTYPE}),
    "prototype_conlyopts_after_copts": ("prototype.c", {"copts": ["-Wmissing-prototypes"], "conlyopts": _NO_PROTOTYPE}),
    "prototype_select": ("prototype.c", {"copts": select({"//conditions:default": _NO_PROTOTYPE})}),
    "quoted_define": ("warn_free.c", {"copts": ["-DDX_FLAGS='\"-O2 -Wall\"'"]}),
    "raw_define": ("warn_free.c", {"copts": ["-DDX_FLAGS=\"it's\""], "features": ["no_copts_tokenization"]}),
}

_HEADERS = {
    "c": ("narrow.h", {}, 1),
    "c_conlyopts": ("narrow.h", {"conlyopts": _NO_CONVERSION}, 0),
    "c_copts": ("narrow.h", {"copts": _NO_CONVERSION}, 0),
    "c_one_string": ("narrow.h", {"copts": [" ".join(_NO_CONVERSION)]}, 0),
    "cpp": ("unused.hpp", {"copts": _FAIL_UNUSED}, 1),
    "cpp_cxxopts": ("unused.hpp", {"copts": _FAIL_UNUSED, "cxxopts": ["-Wno-unused-variable"]}, 0),
    "cpp_deprecated": ("deprecated.hpp", {"copts": _FAIL_DEPRECATED}, 1),
    "cpp_deprecated_off": ("deprecated.hpp", {"copts": _FAIL_DEPRECATED + select({"@rules_cc//cc/compiler:clang-cl": ["/wd4996"], "//conditions:default": ["-Wno-deprecated-declarations"]})}, 0),
    "cpp_lookalike": ("unused.hpp", {"copts": _FAIL_UNUSED + select({"@rules_cc//cc/compiler:clang-cl": ["-I", "/w"], "//conditions:default": ["-I", "-w"]})}, 1),
    "cpp_no_warnings": ("unused.hpp", {"copts": _FAIL_UNUSED + ["-w"]}, 0),
    "cpp_no_warnings_spelled": ("unused.hpp", {"copts": _FAIL_UNUSED + select({"@rules_cc//cc/compiler:clang-cl": ["/w"], "//conditions:default": ["--no-warnings"]})}, 0),
    "cpp_linker_flag": ("unused.hpp", {"copts": ["-Werror", "-Wno-unused-variable", "-Wl,-w"]}, 0),
}

_OBJC_HEADERS = {
    "objc": ("unused.hpp", {"copts": _FAIL_UNUSED}, 1),
    "objc_copts": ("unused.hpp", {"copts": _FAIL_UNUSED + ["-Wno-unused-variable"]}, 0),
    "objc_raw": ("unused.hpp", {"copts": [" ".join(_UNRELATED + _FAIL_UNUSED)], "features": ["no_copts_tokenization"]}, 1),
}

# Why: rules_cc rejects an objc_library with any other compiler.
_OBJC_COMPATIBLE_WITH = select({
    "@rules_cc//cc/compiler:clang": [],
    "//conditions:default": ["@platforms//:incompatible"],
})

_FIXTURE_HEADERS = {
    "raw_package": "//cc/tests/fixtures/raw_copts",
}

# Why: the gcc toolchain targets only Linux, and clang_cl fetches the Windows toolchain, which only --config=ci does on other hosts.
_COMPILERS = {
    "clang": struct(compiler = "llvm", platforms = [], target_compatible_with = []),
    "clang_cl": struct(compiler = "llvm", platforms = ["//tools/platforms:windows_x86_64"], target_compatible_with = cross_tests_compatible_with(host = "windows_x86_64")),
    "gcc": struct(compiler = "gcc", platforms = [], target_compatible_with = platform_constraints("linux_x86_64")),
}

def _relax_impl(_ctx):
    return [platform_common.TemplateVariableInfo({"DX_RELAX": _NO_CAST[0]})]

_relax = rule(
    implementation = _relax_impl,
    doc = "Supplies a warning flag as the make variable DX_RELAX.",
)

def _header_status_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.library[0][ClangSyntaxInfo].statuses))]

_header_status = rule(
    implementation = _header_status_impl,
    doc = "Returns the exit code of the typecheck of a library with one header.",
    attrs = {
        "compiler": attr.string(doc = "C++ compiler flag value to check with."),
        "library": attr.label(doc = "Library to check.", aspects = [clang_syntax_aspect], cfg = toolchain_transition, mandatory = True),
        "platforms": attr.string_list(doc = "Target platform label to check for, or empty to keep the command line value."),
    },
)

def cc_warning_tests(name):
    """Builds each source of _BUILDING, checks the message of each of _FAILING and the exit code of the typecheck of each of _HEADERS, _OBJC_HEADERS and _FIXTURE_HEADERS, with every compiler of _COMPILERS."""
    _relax(name = name + "_relax")
    for case, (src, flags, _) in _FAILING.items():
        cc_library(name = "%s_%s" % (name, case), srcs = [_SOURCES + src], tags = _TAGS, **flags)
    for case, (src, flags) in _BUILDING.items():
        cc_library(name = "%s_%s" % (name, case), tags = _TAGS, **(flags | {"srcs": [_SOURCES + src] + flags.get("srcs", [])}))
    for case, (hdr, flags, _) in _HEADERS.items():
        cc_library(name = "%s_header_%s" % (name, case), hdrs = [_SOURCES + hdr], tags = _TAGS, **flags)
    for case, (hdr, flags, _) in _OBJC_HEADERS.items():
        cc_objc_library(name = "%s_header_%s" % (name, case), hdrs = [_SOURCES + hdr], tags = _TAGS, target_compatible_with = _OBJC_COMPATIBLE_WITH, **flags)
    headers = {case: ("%s_header_%s" % (name, case), code) for case, (_, _, code) in (_HEADERS | _OBJC_HEADERS).items()}
    headers |= {case: (library, 0) for case, library in _FIXTURE_HEADERS.items()}
    for code in [0, 1]:
        write_file(name = "%s_exit_%d" % (name, code), out = "%s_exit_%d.txt" % (name, code), content = [str(code), ""], newline = "unix")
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
        for case, (library, code) in headers.items():
            _header_status(
                name = "%s_%s_header_%s_status" % (name, key, case),
                testonly = True,
                compiler = compiler.compiler,
                library = library,
                platforms = compiler.platforms,
                tags = ["manual"],
                target_compatible_with = compiler.target_compatible_with,
            )
            diff_test(
                name = "%s_%s_header_%s_test" % (name, key, case),
                size = "small",
                file1 = "%s_exit_%d" % (name, code),
                file2 = "%s_%s_header_%s_status" % (name, key, case),
                target_compatible_with = compiler.target_compatible_with,
            )
