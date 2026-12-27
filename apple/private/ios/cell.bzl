"""Shared helpers of the iOS app and framework rules."""

load("@rules_apple//apple:providers.bzl", "AppleBundleInfo")
load("@rules_dx//core/exec:defs.bzl", "exec_only")
load("//apple/private/xcode:launcher.bzl", "XCODE_ATTRS", "apple_ops_launcher")
load("//cli/launcher:defs.bzl", "EXEC_RUNTIME_LAUNCHER_ATTRS")
load("//platforms:defs.bzl", "platform_select")
load(":validate.bzl", "IOS_PLATFORMS")

visibility(["//apple/private/macos", "//apple/tests", "//apple/tests/fixtures/rules_apple_covmap", "//apple/tests/fixtures/shared_core", "//apple/tests/fixtures/swift_app", "//apple/tests/fixtures/swift_app/main", "//apple/tests/fixtures/xcframework_share", "//flutter/private"])

APPLE_BUILD_HOST = exec_only("macos", "apple")

TARGET_PLATFORM = platform_select({name: name for name in IOS_PLATFORMS} | {"default": ""})

def ios_platform(platform):
    """Returns the apple_common platform of one IOS_PLATFORMS row."""
    return apple_common.platform.ios_simulator if platform.variant == "simulator" else apple_common.platform.ios_device

SIMULATOR_RUN_ATTRS = XCODE_ATTRS | EXEC_RUNTIME_LAUNCHER_ATTRS

def simulator_app_rule(implementation, doc, cfg, attrs):
    """Returns a rule that builds one simulator app and that `dx run` installs and opens."""
    return rule(
        implementation = implementation,
        doc = doc,
        cfg = cfg,
        attrs = attrs | SIMULATOR_RUN_ATTRS,
        exec_compatible_with = ["@platforms//os:macos"],
        executable = True,
        fragments = ["apple"],
    )

def simulator_run_info(ctx, bundle_id, archive, files):
    """Returns the DefaultInfo of a target that builds `files` and whose app `dx run` installs and opens."""
    return apple_ops_launcher(ctx, ["simctl", "--bundle-id=" + bundle_id, "--app", archive], files = files)

def simulator_app_providers(ctx, bundle):
    """Returns the providers that forward one simulator app bundle, with the launcher that opens it."""
    info = bundle[AppleBundleInfo]
    providers = [
        simulator_run_info(ctx, info.bundle_id, info.archive, bundle[DefaultInfo].files),
        info,
    ]
    if OutputGroupInfo in bundle:
        providers.append(bundle[OutputGroupInfo])
    return providers
