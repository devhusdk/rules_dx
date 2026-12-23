"""A target with the crate that rust_prost_library compiles, for a test that replays its actions."""

load("@rules_rust//extensions/prost:providers.bzl", "ProstProtoInfo")
load("@rules_rust//extensions/prost/private:prost.bzl", "rust_prost_aspect")
load(":action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")

visibility("//core/env/private/proto")

_prost_replay_aspect = replay_aspect_requiring(rust_prost_aspect)

def _prost_crate_impl(ctx):
    return [
        DefaultInfo(files = depset([ctx.attr.proto[ProstProtoInfo].dep_variant_info.crate_info.output])),
        ctx.attr.proto[AspectReplayInfo],
    ]

prost_crate = rule(
    implementation = _prost_crate_impl,
    doc = "Returns the crate compiled for proto and the actions that generate and compile it.",
    attrs = {"proto": attr.label(aspects = [_prost_replay_aspect], mandatory = True, doc = "The proto_library.")},
)
