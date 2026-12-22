"""The launcher every Apple operation runs through."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "rlocation_path")
load(":license.bzl", "XCODE_LICENSE_ATTR")

visibility(["//apple/private/ios", "//apple/private/signing"])

APPLE_OPS_LAUNCHER_ATTRS = {
    "_runtime": attr.label(
        default = Label("@dx_prebuilt//:runtime"),
        executable = True,
        cfg = no_coverage_transition,
        doc = "dx-runtime, whose apple_ops helper runs the operation.",
    ),
    "_xcode_config": attr.label(
        default = configuration_field(name = "xcode_config_label", fragment = "apple"),
    ),
    "_xcode_license": XCODE_LICENSE_ATTR,
} | NATIVE_LAUNCHER_ATTRS

def apple_ops_launcher(ctx, args, env = []):
    """Returns the DefaultInfo of a launcher that runs apple_ops with args, where a File is passed as its path, and the env descriptor lines."""
    xcode = ctx.attr._xcode_config[apple_common.XcodeVersionConfig].xcode_version()
    files = [arg for arg in args if type(arg) == "File"]
    lines = [
        "program=" + rlocation_path(ctx, ctx.executable._runtime),
        "env=DX_RUNTIME_TOOL\tapple_ops",
        "env=DX_XCODE_VERSION\t" + (str(xcode) if xcode else ""),
    ] + env + [
        "path=" + rlocation_path(ctx, arg) if type(arg) == "File" else "arg=" + arg
        for arg in args
    ]
    launcher, _, runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    return DefaultInfo(
        executable = launcher,
        runfiles = runfiles.merge_all([
            ctx.runfiles(files = files),
            ctx.attr._runtime[0][DefaultInfo].default_runfiles,
        ]),
    )
