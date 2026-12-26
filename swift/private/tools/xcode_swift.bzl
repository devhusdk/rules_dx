"""The macOS Swift commands: native launchers that run a tool with the configured Xcode through dx-runtime."""

load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

def _swift_xcode_launcher_impl(ctx):
    if bool(ctx.file.tool) == bool(ctx.attr.xcode_tool):
        fail("set one of tool and xcode_tool")
    xcode = ctx.attr._xcode_config[apple_common.XcodeVersionConfig].xcode_version()
    return runtime_launcher(ctx, "apple_ops", [
        "arg=xcrun",
        "path=" + rlocation_path(ctx, ctx.file.tool) if ctx.file.tool else "arg=" + ctx.attr.xcode_tool,
        "env=DX_XCODE_VERSION\t" + (str(xcode) if xcode else ""),
    ], [ctx.runfiles(files = ctx.files.tool + ctx.files.data)])

swift_xcode_launcher = rule(
    implementation = _swift_xcode_launcher_impl,
    doc = "A launcher that runs a pinned tool with the SDKs of the configured Xcode, or a tool of that Xcode.",
    attrs = {
        "data": attr.label_list(allow_files = True, doc = "The toolchain files `tool` reads at run time."),
        "tool": attr.label(allow_single_file = True, doc = "The pinned tool to run."),
        "xcode_tool": attr.string(doc = "The name of the Xcode tool to run."),
        "_xcode_config": attr.label(
            default = configuration_field(name = "xcode_config_label", fragment = "apple"),
        ),
    } | RUNTIME_LAUNCHER_ATTRS,
    executable = True,
    fragments = ["apple"],
)
