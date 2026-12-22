"""The macOS `swift` command: a native launcher that runs an Xcode tool through dx-runtime."""

load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")

visibility("private")

def _swift_xcode_launcher_impl(ctx):
    xcode = ctx.attr._xcode_config[apple_common.XcodeVersionConfig].xcode_version()
    return runtime_launcher(ctx, "apple_ops", [
        "arg=" + ctx.attr.tool,
        "env=DX_XCODE_VERSION\t" + (str(xcode) if xcode else ""),
    ])

swift_xcode_launcher = rule(
    implementation = _swift_xcode_launcher_impl,
    doc = "A launcher that runs `tool` from the configured Xcode.",
    attrs = {
        "tool": attr.string(default = "swift", values = ["swift", "llvm-cov", "llvm-profdata"], doc = "The Xcode tool to run."),
        "_xcode_config": attr.label(
            default = configuration_field(name = "xcode_config_label", fragment = "apple"),
        ),
    } | RUNTIME_LAUNCHER_ATTRS,
    executable = True,
    fragments = ["apple"],
)
