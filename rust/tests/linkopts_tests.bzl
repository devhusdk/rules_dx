"""Analysis tests for linkopts on the Rust macros."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_target_test")
load("//core/testing:defs.bzl", "coverage_subject_settings")
load("//platforms:defs.bzl", "platform_select")
load("//rust:defs.bzl", "rust_binary", "rust_library", "rust_shared_library", "rust_static_library", "rust_test")

visibility("private")

_LINK_ARG = "--codegen=link-arg="
_FLAGS = {
    "linux": ["-u", "dx_{crate}", "-u", "dx_{crate}_again"],
    "windows": ["/VERBOSE:REF", "/INCLUDE:dx_{crate}", "/VERBOSE:REF", "/INCLUDE:dx_{crate}_again"],
}
_SCRIPT_FLAG = {"linux": "-Wl,-T,{script}", "windows": "/DEF:{script}"}
_LINK_ORDER = ["left", "base", "right", "own"]

def _flags(crate, os, script = "{script}"):
    flags = _FLAGS[os] + ([_SCRIPT_FLAG[os]] if crate == "base" else [])
    return [flag.format(crate = crate, script = script) for flag in flags]

_ALL_FLAGS = [flag for os in _FLAGS for crate in _LINK_ORDER for flag in _flags(crate, os)]

def _check(env, flags, inputs):
    script = env.ctx.file.script
    ours = [flag.format(script = script.path) for flag in _ALL_FLAGS]
    want = [flag.format(script = script.path) for flag in env.ctx.attr.flags]
    asserts.equals(env, want, [flag for flag in flags if flag in ours], "linkopts in link order")
    asserts.true(env, script in inputs, "%s is not an input of the link" % script.path)

def _rustc_check(env, actions):
    links = [action for action in actions if action.mnemonic == "Rustc"]
    asserts.equals(env, 1, len(links), "Rustc actions")
    for link in links:
        flags = [arg.removeprefix(_LINK_ARG) for arg in link.argv if arg.startswith(_LINK_ARG)]
        _check(env, flags, link.inputs.to_list())

def _cc_info_check(env, target):
    linker_inputs = target[CcInfo].linking_context.linker_inputs.to_list()
    flags = [flag for linker_input in linker_inputs for flag in linker_input.user_link_flags]
    _check(env, flags, [file for linker_input in linker_inputs for file in linker_input.additional_inputs])

def _std_dylib_check(env, target):
    libraries = [library for linker_input in target[CcInfo].linking_context.linker_inputs.to_list() for library in linker_input.libraries]
    std = [library for library in libraries if library.dynamic_library and library.dynamic_library.basename.startswith("libstd-")]
    asserts.equals(env, 1, len(std), "std dylibs that a C++ link of the shared library gets")

def _profiler_runtime_check(count):
    def check(env, target):
        libraries = [library for linker_input in target[CcInfo].linking_context.linker_inputs.to_list() for library in linker_input.libraries]
        archives = [library.static_library or library.pic_static_library for library in libraries]
        profilers = [file for file in archives if file and "profiler_builtins" in file.basename]
        asserts.equals(env, count, len(profilers), "profiler runtimes that a C++ link of the static library gets under coverage")

    return check

def _make_profiler_runtime(platform, count):
    return platform_target_test(
        _profiler_runtime_check(count),
        config_settings = coverage_subject_settings() | {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

def _make(test, check, platform):
    return test(
        check,
        attrs = {
            "flags": attr.string_list(mandatory = True),
            "script": attr.label(allow_single_file = True, mandatory = True),
        },
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_linux_rustc_test = _make(platform_actions_test, _rustc_check, "linux_x86_64")
_windows_rustc_test = _make(platform_actions_test, _rustc_check, "windows_x86_64")
_linux_cc_info_test = _make(platform_target_test, _cc_info_check, "linux_x86_64")
_windows_cc_info_test = _make(platform_target_test, _cc_info_check, "windows_x86_64")
_std_dylib_test = platform_target_test(
    _std_dylib_check,
    config_settings = {
        "//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64")),
        str(Label("@rules_rust//rust/settings:experimental_link_std_dylib")): True,
    },
)

_linux_profiler_runtime_test = _make_profiler_runtime("linux_x86_64", 0)
_windows_profiler_runtime_test = _make_profiler_runtime("windows_x86_64", 1)

def linkopts_tests(name, bin_src, lib_src, script, size = "small"):
    """Checks that the linkopts of a crate stay whole and in order, once each, in every link that reaches the crate."""

    def linkopts(crate):
        return platform_select({os: _flags(crate, os, "$(execpath %s)" % script) for os in _FLAGS} | {"default": []})

    base, left, right = [name + "_" + crate for crate in ["base", "left", "right"]]
    rust_library(name = base, srcs = [lib_src], additional_linker_inputs = [script], linkopts = linkopts("base"), tags = ["manual"])
    rust_library(name = left, srcs = [lib_src], linkopts = linkopts("left"), tags = ["manual"], deps = [":" + base])
    rust_library(name = right, srcs = [lib_src], linkopts = linkopts("right"), tags = ["manual"], deps = [":" + base])
    own = {"deps": [":" + left, ":" + right], "linkopts": linkopts("own"), "tags": ["manual"]}
    rust_binary(name = name + "_bin", srcs = [bin_src], **own)
    rust_test(name = name + "_test", size = size, srcs = [bin_src], **own)
    rust_shared_library(name = name + "_shared", srcs = [lib_src], **own)
    rust_static_library(name = name + "_static", srcs = [lib_src], **own)
    rust_test(name = name + "_crate", size = size, crate = ":" + left, tags = ["manual"])
    std_dylib = name + "_shared_std_dylib"
    _std_dylib_test(name = std_dylib, size = size, target_under_test = ":%s_shared_upstream" % name)
    tests = [":" + std_dylib]
    for os, test in [("linux", _linux_profiler_runtime_test), ("windows", _windows_profiler_runtime_test)]:
        test_name = "%s_static_profiler_runtime_%s" % (name, os)
        test(name = test_name, size = size, target_under_test = ":%s_static_upstream" % name)
        tests.append(":" + test_name)
    for kind, crates, linux_test, windows_test in [
        ("bin", _LINK_ORDER, _linux_rustc_test, _windows_rustc_test),
        ("test", _LINK_ORDER, _linux_rustc_test, _windows_rustc_test),
        ("shared", _LINK_ORDER, _linux_rustc_test, _windows_rustc_test),
        ("static", _LINK_ORDER, _linux_cc_info_test, _windows_cc_info_test),
        ("crate", ["base", "left"], _linux_rustc_test, _windows_rustc_test),
    ]:
        for os, test in [("linux", linux_test), ("windows", windows_test)]:
            test_name = "%s_%s_%s" % (name, kind, os)
            test(
                name = test_name,
                size = size,
                flags = [flag for crate in crates for flag in _flags(crate, os)],
                script = script,
                target_under_test = ":%s_%s_upstream" % (name, kind),
            )
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)
