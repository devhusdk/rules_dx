"""Java classes generated from Protocol Buffers schemas."""

load("@protobuf//bazel:java_proto_library.bzl", _java_proto_library = "java_proto_library")

visibility(["//java"])

def java_proto_library(*, name, proto, **kwargs):
    """Generates the Java classes of a `protobuf_library` and of every library it imports."""
    _java_proto_library(name = name, deps = [proto], **kwargs)
