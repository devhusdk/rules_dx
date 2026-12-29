"""The launcher behind `dx run` on an Android app."""

load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:rlocation.bzl", "runfiles_path")

visibility(["//android/private/packaging", "//flutter/private"])

ANDROID_RUN_ATTRS = {
    "_adb": attr.label(default = Label("@dx_android_sdk//:adb"), cfg = "exec", allow_files = True, doc = "Pinned adb; empty without the platform-tools package."),
    "_emulator": attr.label(default = Label("@dx_android_sdk//:emulator"), cfg = "exec", allow_files = True, doc = "Pinned emulator; empty without the emulator package."),
} | RUNTIME_LAUNCHER_ATTRS

def android_run_info(ctx, files, apk = None, apks_dir = None, app_id = None, app_id_file = None):
    """Returns the DefaultInfo of a target that builds `files` and that `dx run` installs and opens."""
    lines = ["arg=run"]
    inputs = []
    named = [
        ("--adb=", ctx.files._adb),
        ("--emulator=", [file for file in ctx.files._emulator if file.basename in ["emulator", "emulator.exe"]]),
        ("--apk=", [apk] if apk else []),
        ("--apks=", [apks_dir] if apks_dir else []),
        ("--app-file=", [app_id_file] if app_id_file else []),
    ]
    for flag, found in named:
        if len(found) > 0:
            lines.append("prefixed=" + flag + "\t" + runfiles_path(ctx.workspace_name, found[0].short_path))
            inputs.append(found[0])
    if app_id:
        lines.append("arg=--app=" + app_id)
    runfiles = [
        ctx.runfiles(files = inputs + ctx.files._emulator),
        ctx.attr._emulator[DefaultInfo].default_runfiles,
        ctx.attr._adb[DefaultInfo].default_runfiles,
    ]
    return runtime_launcher(ctx, "android_ops", lines, runfiles, files = depset(files))
