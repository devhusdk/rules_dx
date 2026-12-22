"""Analysis tests for the MSVC runtime library a Windows Swift toolchain compiles Swift against."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//config:cross_tests.bzl", "cross_tests_compatible_with")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_target_test")
load("//core:target_toolchain.bzl", "TARGET_TOOLCHAINS", "target_toolchains")

visibility("private")

_TOOLCHAIN = "//core/tests/target_toolchains:swift_windows"
_EXEC_TOOLCHAIN = str(Label("//swift/tests/fixtures/windows_linker_inputs:windows_exec_toolchain"))
_MSVC_CC_TOOLCHAIN = "//core/tests/target_toolchains:msvc_cc"
_WINDOWS = str(Label("//tools/platforms:windows_x86_64"))
_STATIC_CRT = ["-dynamic_link_msvcrt", "static_link_msvcrt"]

_ToolActionsInfo = provider(doc = "Actions of a target built as an exec tool.", fields = ["actions"])

def _exec_tool_impl(ctx):
    return [_ToolActionsInfo(actions = ctx.attr.tool.actions)]

_exec_tool = rule(
    implementation = _exec_tool_impl,
    doc = "Builds tool in the exec configuration and forwards its actions.",
    attrs = {"tool": attr.label(cfg = "exec", mandatory = True)},
)

_RELEASE_DLL_CRT_DEFAULTS = ["-NODEFAULTLIB:msvcrt.lib", "-NODEFAULTLIB:msvcprt.lib"]
_DLL_CRT_DEFAULTS = _RELEASE_DLL_CRT_DEFAULTS + ["-NODEFAULTLIB:msvcrtd.lib", "-NODEFAULTLIB:msvcprtd.lib"]
_IGNORED_DLL_CRT_DEFAULTS = {"MD": [], "MDd": _RELEASE_DLL_CRT_DEFAULTS, "MT": _DLL_CRT_DEFAULTS, "MTd": _DLL_CRT_DEFAULTS}

def _libc_check(want):
    def check(env, actions):
        compiles = [action.argv for action in actions if action.mnemonic == "SwiftCompile"]
        asserts.true(env, compiles, "no SwiftCompile action")
        for argv in compiles:
            libcs = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "-libc"]
            asserts.equals(env, [want], libcs, "-libc values")
        links = [action.argv for action in actions if action.mnemonic == "CppLink"]
        asserts.true(env, links, "no CppLink action")
        for argv in links:
            ignored = [arg.removeprefix("/clang:") for arg in argv if arg.removeprefix("/clang:") in _DLL_CRT_DEFAULTS]
            asserts.equals(env, _IGNORED_DLL_CRT_DEFAULTS[want], ignored, "DLL CRT default libraries the link ignores")

    return check

def _make(features, want, toolchains = [_TOOLCHAIN], compilation_mode = "fastbuild"):
    return platform_actions_test(_libc_check(want), config_settings = {
        "//command_line_option:compilation_mode": compilation_mode,
        "//command_line_option:features": features,
        "//command_line_option:platforms": [_WINDOWS],
        TARGET_TOOLCHAINS: target_toolchains(toolchains),
    })

def _exec_check(env, target):
    _libc_check("MT")(env, target[_ToolActionsInfo].actions)

_static_test = _make(_STATIC_CRT, "MT")
_dynamic_test = _make([], "MD")
_debug_static_test = _make(_STATIC_CRT, "MTd", [_TOOLCHAIN, _MSVC_CC_TOOLCHAIN], "dbg")
_debug_dynamic_test = _make([], "MDd", [_TOOLCHAIN, _MSVC_CC_TOOLCHAIN], "dbg")
_exec_static_test = platform_target_test(_exec_check, cross_tests = True, config_settings = {
    "//command_line_option:extra_execution_platforms": [_WINDOWS],
    "//command_line_option:extra_toolchains": [_EXEC_TOOLCHAIN],
    "//command_line_option:host_features": _STATIC_CRT,
    "//command_line_option:platforms": [_WINDOWS],
})

def windows_crt_tests(name, target_under_test, size):
    """Checks that Swift compiles, exec tools included, name the MSVC runtime library the C toolchain compiles with."""
    tool = name + "_exec_tool"
    _exec_tool(name = tool, testonly = True, tool = target_under_test, tags = ["manual"])
    _static_test(name = name + "_static", target_under_test = target_under_test, size = size)
    _dynamic_test(name = name + "_dynamic", target_under_test = target_under_test, size = size)
    _debug_static_test(name = name + "_debug_static", target_under_test = target_under_test, size = size)
    _debug_dynamic_test(name = name + "_debug_dynamic", target_under_test = target_under_test, size = size)
    _exec_static_test(
        name = name + "_exec_static",
        target_under_test = ":" + tool,
        size = size,
        target_compatible_with = cross_tests_compatible_with("windows_x86_64"),
    )
    native.test_suite(name = name, tests = [":" + name + "_static", ":" + name + "_dynamic", ":" + name + "_debug_static", ":" + name + "_debug_dynamic", ":" + name + "_exec_static"])
