"""Analysis check of what the iOS simulator test runner starts and reserves."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:platform_analysistest.bzl", "platform_target_test")
load("//tools/testing:analysis_actions.bzl", "launch_descriptor_lines")

visibility("private")

def _runner_check(env, target):
    lines = launch_descriptor_lines(env)
    asserts.equals(env, [
        "env=DX_RUNTIME_TOOL\tapple_ops",
        "env=DX_XCODE_VERSION\t16.4.0.16F6",
        "arg=spawn-test",
        "arg=18.5",
        "arg=iPhone 16",
    ], lines[1:])
    runner = target[platform_common.ToolchainInfo].test_runner
    asserts.equals(env, {"resources:ios_simulator:1": ""}, runner.requirements)
    program = lines[0].removeprefix("program=")
    runfiles = [env.ctx.workspace_name + "/" + file.short_path for file in runner.default_runfiles.files.to_list()]
    asserts.true(env, program in [path.replace(env.ctx.workspace_name + "/../", "") for path in runfiles], "no {} in {}".format(program, runfiles))

ios_simulator_test_runner_test = platform_target_test(
    _runner_check,
    config_settings = {
        str(Label("//apple:simulator_runtime")): "18.5",
        "//command_line_option:platforms": [str(Label("@apple_support//platforms:ios_sim_arm64"))],
        "//command_line_option:xcode_version_config": str(Label("//apple/private/provisioning:managed_xcodes")),
    },
)
