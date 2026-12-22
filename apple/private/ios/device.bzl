"""Explicit device export launchers that never run at build time."""

load("//apple/private/xcode:launcher.bzl", "APPLE_OPS_LAUNCHER_ATTRS", "apple_ops_launcher")
load("//apple/private/xcode:version.bzl", "xcode_transition")
load(":app.bzl", "AppleIosDeviceAppInfo")

visibility(["//apple", "//apple/tests"])

def _export_impl(ctx):
    if AppleIosDeviceAppInfo not in ctx.attr.app:
        fail("apple_export: '{}' is not a device apple_ios_app".format(ctx.attr.app.label))
    info = ctx.attr.app[AppleIosDeviceAppInfo]
    return apple_ops_launcher(ctx, ["export", info.bundle_id, info.ipa, info.profile])

_export = rule(
    implementation = _export_impl,
    doc = "A launcher that signs one device app into a distributable IPA.",
    cfg = xcode_transition,
    attrs = {"app": attr.label(doc = "The device apple_ios_app.", mandatory = True)} | APPLE_OPS_LAUNCHER_ATTRS,
    executable = True,
    fragments = ["apple"],
)

def apple_ios_export(name, app, visibility = None):
    """Declares an explicit launcher that signs one device app into a distributable IPA."""
    _export(
        name = name,
        app = app,
        tags = ["manual"],
        visibility = visibility,
    )
