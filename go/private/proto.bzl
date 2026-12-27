"""Go packages generated from Protocol Buffers schemas."""

load("@rules_go//proto:def.bzl", _go_proto_library = "go_proto_library")

visibility(["//go"])

_MESSAGES = Label("@rules_go//proto:go_proto")
_SERVICES = Label("@rules_go//proto:go_grpc_v2")

def go_proto_library(*, name, proto, importpath, grpc = False, compilers = None, **kwargs):
    """Generates the Go package importpath from a `protobuf_library`, with its gRPC services when grpc is true. compilers replaces the protoc plugins for messages."""
    _go_proto_library(
        name = name,
        proto = proto,
        importpath = importpath,
        compilers = (compilers or [_MESSAGES]) + ([_SERVICES] if grpc else []),
        **kwargs,
    )
