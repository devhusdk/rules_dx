"""Pins .NET tool drivers to one target framework, matching the net10.0 lines of the nuget manifest."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetBinaryInfo")

visibility(["//dotnet/private/quality/tools/fsharplint", "//dotnet/private/quality/tools/roslyn_worker", "//tools/docs/dotnet", "//tools/docs/dotnet/csharp", "//tools/docs/dotnet/fsharp"])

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
