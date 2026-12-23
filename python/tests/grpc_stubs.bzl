"""A target with the gRPC stubs that python_grpc_library compiles, for a test that replays their action."""

load("//python/private:grpc.bzl", "PyGrpcStubsInfo", "py_grpc_aspect")
load("//tools/testing:action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")

visibility("//python/tests/conformance")

_grpc_replay_aspect = replay_aspect_requiring(py_grpc_aspect)

def _grpc_stubs_impl(ctx):
    return [
        DefaultInfo(files = ctx.attr.proto[PyGrpcStubsInfo].files),
        ctx.attr.proto[AspectReplayInfo],
    ]

grpc_stubs = rule(
    implementation = _grpc_stubs_impl,
    doc = "Returns the gRPC stubs compiled for proto and the action that writes them.",
    attrs = {"proto": attr.label(aspects = [_grpc_replay_aspect], mandatory = True, doc = "The proto_library.")},
)
