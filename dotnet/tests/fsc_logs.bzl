"""Test-only rules that expose the fsc logs and output directories of an F# library."""

load("//dotnet/private/quality:fsc.bzl", "FscInfo", "fsc_aspect")

def _fsc_logs_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.dep[FscInfo].logs))]

fsc_logs = rule(
    implementation = _fsc_logs_impl,
    attrs = {"dep": attr.label(aspects = [fsc_aspect], mandatory = True)},
)

def _fsc_out_impl(ctx):
    return [DefaultInfo(files = ctx.attr.dep[OutputGroupInfo].dx_fsc_out)]

fsc_out = rule(
    implementation = _fsc_out_impl,
    attrs = {"dep": attr.label(aspects = [fsc_aspect], mandatory = True)},
)
