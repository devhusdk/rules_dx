"""The built packages of an Android app and the test that checks them."""

load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:platform.bzl", "platform_labels")
load("//core:rlocation.bzl", "runfiles_path")
load(":repos.bzl", "ABI_PLATFORMS")

visibility(["//android/private/packaging", "//flutter/private"])

def abis_for_platforms(platforms):
    """Returns the ABI name of each platform; a platform without one stays as its label for abi_errors."""
    if type(platforms) != "list":
        return platforms
    by_label = {label: abi for abi, label in ABI_PLATFORMS.items()}
    return [by_label.get(str(label), str(label)) for label in platform_labels(platforms)]

def single_apk(src, unsigned = False):
    """Returns the one signed or unsigned APK among the default outputs of a target."""
    apks = [
        file
        for file in src[DefaultInfo].files.to_list()
        if file.extension == "apk" and file.basename.endswith("_unsigned.apk") == unsigned
    ]
    if len(apks) != 1:
        fail("android_apk_file: '" + str(src.label) + "' built " + str(len(apks)) + " " + ("unsigned" if unsigned else "signed") + " apk files, want exactly one")
    return apks[0]

def _apk_file_impl(ctx):
    return [DefaultInfo(files = depset([single_apk(ctx.attr.src, ctx.attr.unsigned)]))]

apk_file = rule(
    implementation = _apk_file_impl,
    doc = "Exposes the one signed or unsigned APK an android_binary builds.",
    attrs = {
        "src": attr.label(
            doc = "Target whose default outputs include the built APK.",
            allow_files = True,
            mandatory = True,
        ),
        "unsigned": attr.bool(
            doc = "Selects the unsigned APK instead of the signed one.",
            default = False,
        ),
    },
)

def _package_check_test_impl(ctx):
    lines = [
        "arg=check",
        "path=" + runfiles_path(ctx.workspace_name, ctx.executable._bundletool.short_path),
    ]
    lines.extend(["path=" + runfiles_path(ctx.workspace_name, package.short_path) for package in ctx.files.packages])
    for abi in ctx.attr.abis:
        lines.extend(["arg=--abi", "arg=" + abi])
    runfiles = [
        ctx.runfiles(files = ctx.files.packages + [ctx.executable._bundletool]),
        ctx.attr._bundletool[DefaultInfo].default_runfiles,
    ]
    return [runtime_launcher(ctx, "android_ops", lines, runfiles)]

package_check_test = rule(
    implementation = _package_check_test_impl,
    doc = "Tests that every package is an unsigned APK or a valid App Bundle.",
    test = True,
    attrs = {
        "abis": attr.string_list(default = [], doc = "ABIs every package must hold when one of them holds native code."),
        "packages": attr.label_list(allow_files = [".aab", ".apk"], mandatory = True, doc = "The APKs and App Bundles to check."),
        "_bundletool": attr.label(default = Label("//android/private/packaging:bundletool"), cfg = "target", executable = True, doc = "Pinned bundletool."),
    } | RUNTIME_LAUNCHER_ATTRS,
)
