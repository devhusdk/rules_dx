"""The launcher every Apple operation runs through."""

load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:rlocation.bzl", "rlocation_path")
load(":license.bzl", "XCODE_LICENSE_ATTR")

visibility(["//apple/private/ios", "//apple/private/signing", "//apple/private/toolchain"])

XCODE_ATTRS = {
    "_xcode_config": attr.label(
        default = configuration_field(name = "xcode_config_label", fragment = "apple"),
    ),
    "_xcode_license": XCODE_LICENSE_ATTR,
}

APPLE_OPS_LAUNCHER_ATTRS = XCODE_ATTRS | RUNTIME_LAUNCHER_ATTRS

def xcode_version(ctx):
    """Returns the version of the Xcode this build resolved, or "" when there is none."""
    version = ctx.attr._xcode_config[apple_common.XcodeVersionConfig].xcode_version()
    return str(version) if version else ""

def xcode_line(version):
    """Returns the descriptor line that tells apple_ops which Xcode to run."""
    return "env=DX_XCODE_VERSION\t" + version

def apple_ops_launcher(ctx, args, env = [], files = None):
    """Returns the DefaultInfo of a launcher that runs apple_ops with args, where a File is passed as its path, and the env descriptor lines, and that builds `files`."""
    inputs = [arg for arg in args if type(arg) == "File"]
    lines = [xcode_line(xcode_version(ctx))] + env + [
        "path=" + rlocation_path(ctx, arg) if type(arg) == "File" else "arg=" + arg
        for arg in args
    ]
    return runtime_launcher(ctx, "apple_ops", lines, [ctx.runfiles(files = inputs)], files = files)
