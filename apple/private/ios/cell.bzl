"""Shared helpers of the iOS app and framework rules."""

load("@rules_apple//apple:providers.bzl", "AppleBundleInfo")
load("@rules_dx//core/exec:defs.bzl", "exec_only")
load("//platforms:defs.bzl", "platform_select")
load(":validate.bzl", "IOS_PLATFORMS")

visibility(["//apple/private/macos", "//apple/tests", "//apple/tests/fixtures/rules_apple_covmap", "//apple/tests/fixtures/shared_core", "//apple/tests/fixtures/swift_app", "//apple/tests/fixtures/swift_app/main", "//apple/tests/fixtures/xcframework_share", "//flutter/private"])

APPLE_BUILD_HOST = exec_only("macos", "apple")

TARGET_PLATFORM = platform_select({name: name for name in IOS_PLATFORMS} | {"default": ""})

def ios_platform(platform):
    """Returns the apple_common platform of one IOS_PLATFORMS row."""
    return apple_common.platform.ios_simulator if platform.variant == "simulator" else apple_common.platform.ios_device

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
