"""Test-only rule that exposes the elixirc logs of an Elixir target."""

load("//erlang/private/quality:elixirc.bzl", "ElixircInfo", "elixirc_aspect")

visibility("private")

def _elixirc_logs_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.dep[ElixircInfo].logs))]

elixirc_logs = rule(
    implementation = _elixirc_logs_impl,
    attrs = {"dep": attr.label(aspects = [elixirc_aspect], mandatory = True)},
)
