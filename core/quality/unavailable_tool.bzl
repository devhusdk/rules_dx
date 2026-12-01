"""Marks an executable tool that has no build for the current execution platform."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:no_coverage.bzl", "no_coverage_transition")

visibility("public")

DxUnavailableToolInfo = provider(
    doc = "Marks a stub standing in for a tool that is unavailable on this execution platform.",
    fields = {"tool": "The tool name."},
)

def _dx_unavailable_tool_impl(ctx):
    message = ctx.attr.message or ctx.attr.tool + " is unavailable on this execution platform"
    launcher, _, runfiles = write_native_launcher(ctx, "fail=" + message + "\n")
    return [
        DefaultInfo(executable = launcher, runfiles = runfiles),
        DxUnavailableToolInfo(tool = ctx.attr.tool),
    ]

dx_unavailable_tool = rule(
    implementation = _dx_unavailable_tool_impl,
    attrs = NATIVE_LAUNCHER_ATTRS | {
        "_exec_launcher": attr.label(default = Label("//cli/launcher:fail_launcher"), executable = True, cfg = no_coverage_transition, doc = "The launcher; a shell stub off Windows so a stub needs no native build."),
        "message": attr.string(doc = "Error the stub prints when run; defaults to the platform message."),
        "tool": attr.string(doc = "Name of the tool that is unavailable.", mandatory = True),
    },
    executable = True,
    doc = "An executable that refuses to run, selected where a tool has no build.",
)
