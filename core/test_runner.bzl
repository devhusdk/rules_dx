"""The runner of tests that no execution platform can start itself, carried by a toolchain of Bazel's default test toolchain type."""

load("//core:platform_key.bzl", "except_on")
load("//core:toolchain_flag.bzl", "toolchain_flag_rule")

visibility(["//apple/private/toolchain", "//core/..."])

_TOOLCHAIN_TYPE = Label("@bazel_tools//tools/test:default_test_toolchain_type")

DxTestRunnerInfo = provider(
    doc = "The program that starts a test binary on the device of its target platform. It finds the binary in DX_TEST_BINARY.",
    fields = {
        "default_runfiles": "Runfiles of the program.",
        "descriptor": "Launch descriptor file the program reads beside itself.",
        "files_to_run": "FilesToRunProvider of the program.",
        "requirements": "Execution requirements of a test action that runs the program.",
    },
)

test_runner_flag = toolchain_flag_rule(_TOOLCHAIN_TYPE)

TEST_RUNNER_COMPATIBLE_WITH = except_on([Label("//core/platforms:ios_without_test_runner")])

def dx_test_runner(ctx):
    """Returns the DxTestRunnerInfo that runs the test ctx builds, or None when its execution platform starts the binary itself."""
    toolchain = ctx.exec_groups["test"].toolchains[_TOOLCHAIN_TYPE]
    return getattr(toolchain, "test_runner", None) if toolchain != None else None

def dx_test_runner_error(shard_count, coverage):
    """Returns why a test runner cannot run a test with shard_count, or under coverage, or "" when it can."""
    if shard_count > 1:
        return "a test that runs on a simulator or device cannot be sharded; remove shard_count"
    if coverage:
        return "a test that runs on a simulator or device collects no coverage; leave it out of the coverage run"
    return ""
