"""The launcher every Apple operation runs through."""

load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:rlocation.bzl", "rlocation_path")
load(":license.bzl", "XCODE_LICENSE_ATTR")

visibility(["//apple/private/ios", "//apple/private/signing"])

APPLE_OPS_LAUNCHER_ATTRS = {
    "_xcode_config": attr.label(
        default = configuration_field(name = "xcode_config_label", fragment = "apple"),
    ),
    "_xcode_license": XCODE_LICENSE_ATTR,
} | RUNTIME_LAUNCHER_ATTRS

def apple_ops_launcher(ctx, args, env = []):
    """Returns the DefaultInfo of a launcher that runs apple_ops with args, where a File is passed as its path, and the env descriptor lines."""
    xcode = ctx.attr._xcode_config[apple_common.XcodeVersionConfig].xcode_version()
    files = [arg for arg in args if type(arg) == "File"]
    lines = ["env=DX_XCODE_VERSION\t" + (str(xcode) if xcode else "")] + env + [
        "path=" + rlocation_path(ctx, arg) if type(arg) == "File" else "arg=" + arg
        for arg in args
    ]
    return runtime_launcher(ctx, "apple_ops", lines, [ctx.runfiles(files = files)])
