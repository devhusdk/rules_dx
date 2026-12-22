"""Marks an executable tool that has no build for the current execution platform."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")

visibility("public")

DxUnavailableToolInfo = provider(
    doc = "Marks a stub standing in for a tool that is unavailable on this execution platform.",
    fields = {
        "message": "Why the tool does not run.",
        "tool": "The tool name.",
    },
)

DxRecordedReasonsInfo = provider(
    doc = "The recorded reasons that languages and tools do not run on one platform.",
    fields = {
        "langs": "Language name to its reason.",
        "platform": "The platform name, or empty on a platform that is no host.",
        "platform_reason": "The reason that covers the whole platform, or empty.",
        "tools": "Tool name to its reason.",
    },
)

def unavailable_message(recorded, tool, lang = "", reasons = {}):
    """Returns why a tool does not run on the recorded platform, worded to follow the tool name."""
    platform = recorded.platform
    if not platform:
        return "unavailable on this execution platform"
    reason = reasons.get(platform) or recorded.tools.get(tool) or recorded.langs.get(lang) or recorded.platform_reason
    return "not supported on " + platform + (". Reason: " + reason if reason else "")

def _dx_unavailable_tool_impl(ctx):
    tool = ctx.attr.tool
    message = ctx.attr.message or unavailable_message(ctx.attr._recorded[DxRecordedReasonsInfo], tool, ctx.attr.lang, ctx.attr.reasons)
    launcher, _, runfiles = write_native_launcher(ctx, "fail=" + (ctx.attr.message or tool + " is " + message) + "\n")
    return [
        DefaultInfo(executable = launcher, runfiles = runfiles),
        DxUnavailableToolInfo(message = message, tool = tool),
    ]

dx_unavailable_tool = rule(
    implementation = _dx_unavailable_tool_impl,
    attrs = NATIVE_LAUNCHER_ATTRS | {
        "_recorded": attr.label(default = Label("//core/quality/reasons"), providers = [DxRecordedReasonsInfo], doc = "The recorded reasons of the current platform."),
        "lang": attr.string(doc = "Language whose lang.json reason applies to the tool where the tool has none of its own."),
        "message": attr.string(doc = "Error the stub prints when run; defaults to the platform and the recorded reason."),
        "reasons": attr.string_dict(doc = "Platform name to the reason the tool has no build there, for a tool with no support record."),
        "tool": attr.string(doc = "Name of the tool that is unavailable.", mandatory = True),
    },
    executable = True,
    doc = "An executable that refuses to run and says why, selected where a tool has no build.",
)
