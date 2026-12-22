"""Shared iOS library cell constants and helpers for apps and frameworks."""

load("@rules_apple//apple:providers.bzl", "AppleBundleInfo")
load("@rules_dx//core:platform_key.bzl", "target_has", "target_is_os")
load("@rules_dx//core:platform_support.bzl", "compatible_with", "platform_support")
load("@rules_dx//core/exec:defs.bzl", "exec_only")
load("//apple/private/xcode:license.bzl", "XCODE_LICENSE_ATTR")

visibility(["//apple/tests", "//apple/tests/fixtures/rules_apple_covmap", "//apple/tests/fixtures/shared_core", "//apple/tests/fixtures/swift_app", "//apple/tests/fixtures/swift_app/main", "//apple/tests/fixtures/xcframework_share", "//flutter/private"])

MULTI_CPUS = {
    "device/arm64": "arm64",
    "simulator/arm64": "sim_arm64",
    "simulator/x86_64": "x86_64",
}

MACH_O_PLATFORMS = {
    "device": "2",
    "simulator": "7",
}

PLATFORM_SUPPORT = platform_support(
    [Label("@platforms//os:ios"), Label("@platforms//os:macos")],
    "apple",
)

APPLE_HOSTS = compatible_with(PLATFORM_SUPPORT)

APPLE_BUILD_HOST = exec_only("macos", "apple")

def target_cell(ctx):
    """Returns the environment/arch cell of the target platform, or empty off iOS."""
    if not target_is_os(ctx, "_ios"):
        return ""
    environment = "simulator" if target_has(ctx, ctx.attr._simulator) else "device"
    if target_has(ctx, ctx.attr._arm64):
        return environment + "/arm64"
    if target_has(ctx, ctx.attr._x86_64):
        return environment + "/x86_64"
    return environment + "/unknown"

def ios_platform(environment):
    """Returns the apple_common platform for one environment."""
    return apple_common.platform.ios_simulator if environment == "simulator" else apple_common.platform.ios_device

def simulator_app_providers(ctx, bundle):
    """Returns the providers that forward one simulator app bundle, with its runner linked under the target's name."""
    source = bundle[DefaultInfo].files_to_run.executable
    default_info = DefaultInfo(
        files = bundle[DefaultInfo].files,
        runfiles = bundle[DefaultInfo].default_runfiles,
    )
    if source != None:
        runner = ctx.actions.declare_file(ctx.label.name)
        ctx.actions.symlink(output = runner, target_file = source, is_executable = True)
        default_info = DefaultInfo(
            files = depset([runner], transitive = [bundle[DefaultInfo].files]),
            runfiles = ctx.runfiles(files = [runner]).merge(bundle[DefaultInfo].default_runfiles),
            executable = runner,
        )
    providers = [default_info, bundle[AppleBundleInfo]]
    if OutputGroupInfo in bundle:
        providers.append(bundle[OutputGroupInfo])
    return providers

CELL_ATTRS = {
    "xcode_version": attr.string(
        doc = "Xcode version the build must belong to, or empty to skip the check.",
        default = "",
    ),
    "_arm64": attr.label(default = "@platforms//cpu:aarch64"),
    "_dx": attr.label(
        default = Label("@dx_prebuilt//dx:apple_ops"),
        cfg = "exec",
        executable = True,
        doc = "dx, whose apple_ops subcommand runs the check.",
    ),
    "_ios": attr.label(default = "@platforms//os:ios"),
    "_simulator": attr.label(default = "@apple_support//constraints:simulator"),
    "_x86_64": attr.label(default = "@platforms//cpu:x86_64"),
    "_xcode_config": attr.label(
        default = configuration_field(
            name = "xcode_config_label",
            fragment = "apple",
        ),
    ),
    "_xcode_license": XCODE_LICENSE_ATTR,
}
