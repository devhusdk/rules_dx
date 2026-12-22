"""Test-only rule that exposes the Roslyn SARIF logs of a C# library."""

load("@rules_dx//dotnet/private/quality:roslyn.bzl", "RoslynInfo", "roslyn_aspect")

visibility("private")

def _roslyn_sarif_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.dep[RoslynInfo].sarifs))]

roslyn_sarif = rule(
    implementation = _roslyn_sarif_impl,
    attrs = {"dep": attr.label(aspects = [roslyn_aspect], mandatory = True)},
)
