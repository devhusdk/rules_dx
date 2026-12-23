"""Test-only rule that exposes the elixirc logs of an Elixir target."""

load("//erlang/private/quality:elixirc.bzl", "ElixircInfo", "elixirc_aspect")
load("//tools/testing:action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")

visibility("private")

_replay_aspect = replay_aspect_requiring(elixirc_aspect)

def _elixirc_logs_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.attr.dep[ElixircInfo].logs)),
        ctx.attr.dep[AspectReplayInfo],
    ]

elixirc_logs = rule(
    implementation = _elixirc_logs_impl,
    attrs = {"dep": attr.label(aspects = [_replay_aspect], mandatory = True)},
)
