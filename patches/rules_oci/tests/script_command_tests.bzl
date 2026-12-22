"""Tests that an image built on Windows can pass JSON to its script."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")
load("//tools/testing:analysis_actions.bzl", "batch_refused_arguments")

visibility("private")

_WINDOWS = [str(Label("//tools/platforms:windows_x86_64_no_msvc"))]

def _check(env, actions):
    images = [action for action in actions if action.mnemonic == "OCIImage"]
    asserts.equals(env, 1, len(images))
    for action in images:
        executable = action.argv[0]
        asserts.false(env, executable.endswith(".sh"), "Windows cannot run {}".format(executable))
        if executable.endswith((".bat", ".cmd")):
            asserts.equals(env, [], batch_refused_arguments(action), "{} is a batch file".format(executable))

windows_script_command_test = platform_actions_test(
    _check,
    config_settings = {
        "//command_line_option:extra_execution_platforms": _WINDOWS,
        "//command_line_option:platforms": _WINDOWS,
    },
)
