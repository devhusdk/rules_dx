"""Test-only rule that exposes the fsc logs of an F# library."""

load("//dotnet/private/quality:fsc.bzl", "FscInfo", "fsc_aspect")
load("//tools/testing:action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")

visibility(["//fsharp/tests/fixtures/fsc_log"])

_replay_aspect = replay_aspect_requiring(fsc_aspect)

def _fsc_logs_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.attr.dep[FscInfo].logs)),
        ctx.attr.dep[AspectReplayInfo],
    ]

fsc_logs = rule(
    implementation = _fsc_logs_impl,
    attrs = {"dep": attr.label(aspects = [_replay_aspect], mandatory = True)},
)
