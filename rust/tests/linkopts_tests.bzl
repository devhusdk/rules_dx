"""Analysis tests for linkopts on the Rust macros."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_target_test")
load("//platforms:defs.bzl", "platform_select")
load("//rust:defs.bzl", "rust_binary", "rust_library", "rust_shared_library", "rust_static_library", "rust_test")

visibility("private")

_LIB = {"linux": "-Wl,--defsym=dx_lib=1", "windows": "/STACK:2097152"}
_OWN = {"linux": "-Wl,--defsym=dx_own=1", "windows": "/HEAP:2097152"}
_FLAGS = _LIB.values() + _OWN.values()

def _rustc_check(env, actions):
    argvs = [action.argv for action in actions if action.mnemonic == "Rustc"]
    asserts.equals(env, 1, len(argvs), "Rustc actions")
    argv = argvs[0] if argvs else []
    asserts.equals(env, env.ctx.attr.flags, [flag for flag in _FLAGS if "--codegen=link-arg=" + flag in argv], "linkopts in the Rustc argv")

def _cc_info_check(env, target):
    flags = [
        flag
        for linker_input in target[CcInfo].linking_context.linker_inputs.to_list()
        for flag in linker_input.user_link_flags
    ]
    asserts.equals(env, env.ctx.attr.flags, [flag for flag in _FLAGS if flag in flags], "linkopts in CcInfo")

def _make(test, check, platform):
    return test(
        check,
        attrs = {"flags": attr.string_list(mandatory = True)},
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_linux_rustc_test = _make(platform_actions_test, _rustc_check, "linux_x86_64")
_windows_rustc_test = _make(platform_actions_test, _rustc_check, "windows_x86_64")
_linux_cc_info_test = _make(platform_target_test, _cc_info_check, "linux_x86_64")
_windows_cc_info_test = _make(platform_target_test, _cc_info_check, "windows_x86_64")

def _linkopts(flags):
    return platform_select({os: [flag] for os, flag in flags.items()} | {"default": []})

def linkopts_tests(name, bin_src, lib_src, size = "small"):
    """Checks that linkopts reach the link of the crate that sets them and of every crate that links it."""
    lib = name + "_lib"
    rust_library(name = lib, srcs = [lib_src], linkopts = _linkopts(_LIB), tags = ["manual"])
    rust_binary(name = name + "_bin", srcs = [bin_src], linkopts = _linkopts(_OWN), tags = ["manual"], deps = [":" + lib])
    rust_test(name = name + "_crate", size = size, crate = ":" + lib, tags = ["manual"])
    rust_test(name = name + "_test", size = size, srcs = [bin_src], linkopts = _linkopts(_OWN), tags = ["manual"])
    rust_shared_library(name = name + "_shared", srcs = [lib_src], linkopts = _linkopts(_OWN), tags = ["manual"])
    rust_static_library(name = name + "_static", srcs = [lib_src], linkopts = _linkopts(_OWN), tags = ["manual"])
    tests = []
    for kind, flags, linux_test, windows_test in [
        ("bin", [_LIB, _OWN], _linux_rustc_test, _windows_rustc_test),
        ("crate", [_LIB], _linux_rustc_test, _windows_rustc_test),
        ("test", [_OWN], _linux_rustc_test, _windows_rustc_test),
        ("shared", [_OWN], _linux_rustc_test, _windows_rustc_test),
        ("static", [_OWN], _linux_cc_info_test, _windows_cc_info_test),
    ]:
        for os, test in [("linux", linux_test), ("windows", windows_test)]:
            test_name = "%s_%s_%s" % (name, kind, os)
            test(name = test_name, size = size, flags = [flag[os] for flag in flags], target_under_test = ":%s_%s_upstream" % (name, kind))
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)
