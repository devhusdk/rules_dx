"""Shared iOS library cell constants and helpers for apps, frameworks and libraries."""

load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("@rules_dx//core:platform_key.bzl", "target_is_os")
load("@rules_dx//core:platform_support.bzl", "compatible_with", "platform_support")
load("//apple/private/xcode:license.bzl", "XCODE_LICENSE_ATTR")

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
    "//apple/private/ios:cell.bzl",
    "APPLE_HOSTS",
    [["@platforms//os:ios"], ["@platforms//os:macos"]],
    [Label("@platforms//os:ios"), Label("@platforms//os:macos")],
)

APPLE_HOSTS = compatible_with(PLATFORM_SUPPORT)

def apple_build_host(host_constraints):
    """Returns the target_compatible_with that allows only a macOS build host."""
    if "@platforms//os:osx" in host_constraints:
        return []
    return [Label("@platforms//:incompatible")]

APPLE_BUILD_HOST = apple_build_host(HOST_CONSTRAINTS)

def ios_host_simulator(host_constraints):
    """Returns the iOS simulator platform whose arch the build host runs."""
    if "@platforms//cpu:x86_64" in host_constraints:
        return Label("@apple_support//platforms:ios_x86_64")
    return Label("@apple_support//platforms:ios_sim_arm64")

IOS_HOST_SIMULATOR = ios_host_simulator(HOST_CONSTRAINTS)

def has(ctx, constraint):
    """Returns whether the target platform has one constraint value."""
    return ctx.target_platform_has_constraint(constraint[platform_common.ConstraintValueInfo])

def target_cell(ctx):
    """Returns the environment/arch cell of the target platform, or empty off iOS."""
    if not target_is_os(ctx, "_ios"):
        return ""
    environment = "simulator" if has(ctx, ctx.attr._simulator) else "device"
    if has(ctx, ctx.attr._arm64):
        return environment + "/arm64"
    if has(ctx, ctx.attr._x86_64):
        return environment + "/x86_64"
    return environment + "/unknown"

def ios_platform(environment):
    """Returns the apple_common platform for one environment."""
    return apple_common.platform.ios_simulator if environment == "simulator" else apple_common.platform.ios_device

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
