"""C++ classes generated from Protocol Buffers schemas."""

load("@protobuf//bazel:cc_proto_library.bzl", _cc_proto_library = "cc_proto_library")

visibility(["//cc"])

def cc_proto_library(*, name, proto, **kwargs):
    """Generates the C++ classes of a `protobuf_library` and of every library it imports."""
    _cc_proto_library(name = name, deps = [proto], **kwargs)
