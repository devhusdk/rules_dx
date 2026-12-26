"""Analysis tests of the replayed compile action."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load(":compile_log.bzl", "compile_log")

visibility("private")

def _xcode_env_impl(env, target):
    replays = [action for action in target.actions if action.mnemonic == "CompileLog"]
    asserts.equals(env, ["MacOSX"], [action.env.get("APPLE_SDK_PLATFORM") for action in replays])
    asserts.equals(env, ["C"], [action.env.get("LC_ALL") for action in replays])

_xcode_env_test = platform_target_test(
    _xcode_env_impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:macos_arm64"))},
)

def compile_log_tests(name, objc):
    """Checks that the replay of the compile of objc, an Objective-C library, gets the Xcode variables."""
    compile_log(
        name = name + "_objc",
        testonly = True,
        mnemonic = "ObjcCompile",
        tags = ["manual"],
        target = objc,
    )
    _xcode_env_test(
        name = name + "_xcode_env",
        size = "small",
        target_under_test = name + "_objc",
    )
