"""Test-only rule that exposes the fsc logs of an F# library."""

load("//dotnet/private/quality:fsc.bzl", "FscInfo", "fsc_aspect")

def _fsc_logs_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.dep[FscInfo].logs))]

fsc_logs = rule(
    implementation = _fsc_logs_impl,
    attrs = {"dep": attr.label(aspects = [fsc_aspect], mandatory = True)},
)
