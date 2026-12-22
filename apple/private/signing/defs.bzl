"""Explicit macOS signing and notarization launchers that never run at build time."""

load("@rules_apple//apple:providers.bzl", "AppleBundleInfo")
load("//apple/private/bundle:defs.bzl", "display")
load("//apple/private/xcode:launcher.bzl", "APPLE_OPS_LAUNCHER_ATTRS", "apple_ops_launcher")
load("//apple/private/xcode:version.bzl", "xcode_transition")
load(":validate.bzl", "macos_bundle_errors")

visibility(["//apple", "//apple/tests"])

_MACROS = {
    "codesign": "apple_macos_sign",
    "notarize": "apple_macos_notarize",
}

def _launcher_impl(ctx):
    kind = _MACROS[ctx.attr.op]
    label = display(ctx.attr.app.label)
    if AppleBundleInfo not in ctx.attr.app:
        fail("{}: '{}' is not a macOS application".format(kind, label))
    info = ctx.attr.app[AppleBundleInfo]
    errors = macos_bundle_errors(kind, label, info.platform_type, info.bundle_extension, info.bundle_id)
    if errors:
        fail("\n".join(errors))
    args = [ctx.attr.op, info.bundle_id]
    if ctx.attr.op == "codesign":
        args.extend([info.archive, info.entitlements or ""])
    return apple_ops_launcher(ctx, args)

_launcher = rule(
    implementation = _launcher_impl,
    doc = "A launcher that signs or notarizes one macOS app.",
    cfg = xcode_transition,
    attrs = {
        "app": attr.label(doc = "The macOS application.", mandatory = True),
        "op": attr.string(doc = "The operation: codesign or notarize.", mandatory = True, values = _MACROS.keys()),
    } | APPLE_OPS_LAUNCHER_ATTRS,
    executable = True,
    fragments = ["apple"],
)

def apple_macos_sign(name, app, visibility = None):
    """Declares an explicit launcher that signs one macOS app with a Developer ID."""
    _launcher(
        name = name,
        app = app,
        op = "codesign",
        tags = ["manual"],
        visibility = visibility,
    )

def apple_macos_notarize(name, app, visibility = None):
    """Declares an explicit launcher that notarizes and staples one signed macOS app."""
    _launcher(
        name = name,
        app = app,
        op = "notarize",
        tags = ["manual"],
        visibility = visibility,
    )
