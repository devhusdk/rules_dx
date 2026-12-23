"""Tests that on Windows an image action runs a shell with its script, which can then get any argument."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_actions_test")

visibility("private")

_WINDOWS = [str(Label("//tools/platforms:windows_x86_64_no_msvc"))]

def _check(env, actions):
    found = [action for action in actions if action.mnemonic == env.ctx.attr.mnemonic]
    asserts.equals(env, 1, len(found))
    for action in found:
        executable, script = action.argv[:2]
        asserts.false(env, executable.endswith((".sh", ".bat", ".cmd")), "{} is not a shell".format(executable))
        asserts.true(env, script.endswith(".sh"), "the shell gets {} instead of a script".format(script))

windows_script_command_test = platform_actions_test(
    _check,
    attrs = {"mnemonic": attr.string(mandatory = True)},
    config_settings = {
        "//command_line_option:extra_execution_platforms": _WINDOWS,
        "//command_line_option:platforms": _WINDOWS,
    },
)
