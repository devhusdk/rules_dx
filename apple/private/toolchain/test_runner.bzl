"""The toolchain that runs iOS tests in the simulator the machine declares."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//apple/private/xcode:launcher.bzl", "XCODE_ATTRS", "xcode_line", "xcode_version")
load("//cli/launcher:defs.bzl", "native_launch_descriptor_path", "runtime_descriptor")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:test_runner.bzl", "DxTestRunnerInfo")

visibility(["//apple/private/toolchain", "//apple/tests"])

def _ios_simulator_test_runner_impl(ctx):
    xcode = xcode_version(ctx)
    if not xcode:
        fail("{}: no Xcode resolved for this build; running an iOS test needs a macOS host with Xcode".format(ctx.label))
    descriptor = ctx.actions.declare_file(native_launch_descriptor_path(ctx.label.name))
    ctx.actions.write(descriptor, runtime_descriptor(ctx, ctx.executable._runtime, "apple_ops", [
        xcode_line(xcode),
        "arg=spawn-test",
        "path=" + rlocation_path(ctx, ctx.file.enter),
        "arg=" + ctx.attr._simulator_runtime[BuildSettingInfo].value,
        "arg=" + ctx.attr.device_type,
    ]))
    return [
        DefaultInfo(files = depset([descriptor])),
        platform_common.ToolchainInfo(test_runner = DxTestRunnerInfo(
            default_runfiles = ctx.runfiles(files = [ctx.file.enter]).merge_all([
                program[DefaultInfo].default_runfiles
                for program in [ctx.attr.enter, ctx.attr._launcher, ctx.attr._runtime]
            ]),
            descriptor = descriptor,
            files_to_run = ctx.attr._launcher[DefaultInfo].files_to_run,
            requirements = {"resources:ios_simulator:1": ""},
        )),
    ]

ios_simulator_test_runner = rule(
    implementation = _ios_simulator_test_runner_impl,
    doc = "Runs a test binary with `apple_ops spawn-test` in the booted simulator of `//apple:simulator_runtime`.",
    attrs = {
        "device_type": attr.string(mandatory = True, doc = "Simulator device type the declared simulator has."),
        "enter": attr.label(mandatory = True, allow_single_file = True, doc = "Shared library for the simulator that gives the test its working directory and PATH, which `simctl spawn` replaces."),
        "_launcher": attr.label(default = Label("@dx_prebuilt//:launcher"), executable = True, cfg = "exec"),
        "_runtime": attr.label(default = Label("@dx_prebuilt//:runtime"), executable = True, cfg = "exec"),
        "_simulator_runtime": attr.label(default = Label("//apple:simulator_runtime")),
    } | XCODE_ATTRS,
    fragments = ["apple"],
)
