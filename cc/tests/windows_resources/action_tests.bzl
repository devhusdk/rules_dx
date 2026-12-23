"""Analysis test that a resource compile action declares the clang its compiler runs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//core:platform_key.bzl", "strip_exe")
load("//tools/testing:analysis_actions.bzl", "single_action")

visibility("private")

def _preprocessor_impl(env, _target):
    action = single_action(env, "WindowsRc")
    if action:
        tools = [strip_exe(file.basename) for file in action.inputs.to_list() if file.dirname == action.argv[0].rpartition("/")[0]]
        asserts.true(env, "clang" in tools, "no clang beside the resource compiler: %s" % tools)

preprocessor_test = platform_target_test(
    _preprocessor_impl,
    config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:windows_x86_64"))},
)
