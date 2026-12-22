"""Tests for the NDK API level and the Android launcher actions."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//android/private/toolchain:cc_toolchain_config.bzl", "NdkToolchainLevelInfo")
load("//core:platform_key.bzl", "platform_constraints", "strip_exe")
load("//core/testing:defs.bzl", "actions_test", "target_test")
load("//tools/testing:analysis_actions.bzl", "single_action")

visibility(["//android/tests/fixtures/native_lib"])

def _level_impl(env, target):
    info = target[NdkToolchainLevelInfo]
    asserts.equals(env, env.ctx.attr.want_level, info.api_level)
    asserts.equals(env, env.ctx.attr.want_target, info.clang_target)

_attrs = {"want_level": attr.int(), "want_target": attr.string()}

_floor_test = target_test(_level_impl, attrs = _attrs)
_selected_test = target_test(
    _level_impl,
    attrs = _attrs,
    config_settings = {str(Label("//android:api_level")): 34},
)

def _ops_launcher_impl(env, actions):
    lines = []
    for action in actions:
        if any([output.basename.endswith(".launch") for output in action.outputs.to_list()]):
            lines = action.content.splitlines()
    asserts.true(env, len(lines) >= 2, str(lines))
    asserts.true(env, lines[0].startswith("program=") and strip_exe(lines[0]).endswith("cli/runtime/dx_runtime"), str(lines))
    asserts.equals(env, "env=DX_RUNTIME_TOOL\tandroid_ops", lines[1])
    asserts.true(env, "arg=adb" in lines, str(lines))

_ops_launcher_test = actions_test(_ops_launcher_impl)

def _apk_set_action_impl(env, _actions):
    action = single_action(env, "DxApkSet")
    argv = action.argv if action else []
    asserts.true(env, len(argv) >= 3, str(argv))
    asserts.equals(env, "android_ops", strip_exe(argv[0].replace("\\", "/").split("/")[-1]) if argv else "", str(argv))
    asserts.equals(env, ["android_ops", "apk-set"], argv[1:3], str(argv))

_apk_set_action_test = actions_test(_apk_set_action_impl)

def android_ops_tests(name, launcher, apk_set, size = "small"):
    """Checks that adb launchers run dx-runtime's android_ops helper and APK sets run `dx android_ops`."""
    _ops_launcher_test(name = name + "_launcher", size = size, target_under_test = launcher)
    _apk_set_action_test(name = name + "_apk_set", size = size, target_under_test = apk_set)
    native.test_suite(name = name, tests = [":" + name + "_launcher", ":" + name + "_apk_set"])

def _analyzes_impl(_env, _target):
    return None

_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))

_COMPILER = str(Label("//cc:compiler"))

_msvc_crt_llvm_test = target_test(_analyzes_impl, config_settings = {
    _COMPILER: "llvm",
    _EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"],
})

_msvc_crt_msvc_test = target_test(_analyzes_impl, config_settings = {
    _COMPILER: "msvc",
    _EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"],
})

def native_lib_msvc_crt_tests(name, target, size = "small"):
    """Asserts the host link of a mixed Rust and C library passes the MSVC CRT check under +crt-static Rust."""
    tests = []
    for compiler, rule in [("llvm", _msvc_crt_llvm_test), ("msvc", _msvc_crt_msvc_test)]:
        test = "{}_{}".format(name, compiler)
        rule(
            name = test,
            size = size,
            target_compatible_with = platform_constraints("windows_x86_64"),
            target_under_test = target,
        )
        tests.append(":" + test)
    native.test_suite(name = name, tests = tests)

def ndk_level_tests(name, size = "small"):
    """Checks the API level the NDK toolchain compiles and links for."""
    _floor_test(
        name = name + "_floor",
        size = size,
        target_under_test = "//android/private/toolchain:fake_config",
        want_level = 31,
        want_target = "aarch64-linux-android31",
    )
    _selected_test(
        name = name + "_selected",
        size = size,
        target_under_test = "//android/private/toolchain:fake_config",
        want_level = 34,
        want_target = "aarch64-linux-android34",
    )
    native.test_suite(name = name, tests = [
        ":" + name + "_floor",
        ":" + name + "_selected",
    ])
