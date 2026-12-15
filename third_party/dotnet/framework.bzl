"""Pins .NET tool drivers to one target framework, matching the net10.0 lines of the nuget manifest."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetBinaryInfo")

DOTNET_TOOL_FRAMEWORK = "net10.0"

def _pin_impl(_settings, _attr):
    return {"@rules_dotnet//dotnet:target_framework": DOTNET_TOOL_FRAMEWORK}

_pin = transition(
    implementation = _pin_impl,
    inputs = [],
    outputs = ["@rules_dotnet//dotnet:target_framework"],
)

def _framework_pinned_impl(ctx):
    actual = ctx.attr.actual[0][DefaultInfo]
    runfiles = ctx.runfiles(transitive_files = actual.files).merge(actual.default_runfiles)
    providers = [DefaultInfo(files = actual.files, runfiles = runfiles)]

    # A consumer that starts the assembly itself takes its dll and
    # runtimeconfig from here rather than searching the runfiles for them.
    if DotnetBinaryInfo in ctx.attr.actual[0]:
        providers.append(ctx.attr.actual[0][DotnetBinaryInfo])
    return providers

framework_pinned = rule(
    implementation = _framework_pinned_impl,
    doc = "Forwards a .NET target built for the pinned tool framework, whatever framework the consumer uses.",
    attrs = {
        "actual": attr.label(mandatory = True, cfg = _pin, doc = "The .NET target to forward."),
    },
)

dotnet_tool_pin = _pin
