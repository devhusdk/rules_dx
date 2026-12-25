"""Test-only rule that exposes the fsc logs of an F# library."""

load("//core/testing:providers.bzl", "DxSubjectInfo")
load("//dotnet/private/quality:fsc.bzl", "FscInfo", "fsc_aspect")
load("//tools/testing:action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")

visibility(["//fsharp/tests/fixtures/fsc_log"])

_replay_aspect = replay_aspect_requiring(fsc_aspect)

def _key_and_resources(replay):
    """Returns the key file and resource arguments of the fsc check, without the names the resources get."""
    return [
        arg.split(",")[0]
        for action in replay.actions.to_list()
        if action.mnemonic == "FSharpFsc"
        for arg in json.decode(action.record)["argv"]
        if arg.startswith("--keyfile:") or arg.startswith("--resource:")
    ]

def _fsc_logs_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.attr.dep[FscInfo].logs)),
        ctx.attr.dep[AspectReplayInfo],
        DxSubjectInfo(fields = {"key_and_resources": " ".join(sorted(_key_and_resources(ctx.attr.dep[AspectReplayInfo].replay)))}),
    ]

fsc_logs = rule(
    implementation = _fsc_logs_impl,
    attrs = {"dep": attr.label(aspects = [_replay_aspect], mandatory = True)},
)
