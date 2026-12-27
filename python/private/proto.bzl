"""Python modules generated from Protocol Buffers schemas."""

load("@protobuf//bazel:py_proto_library.bzl", "py_proto_library")

visibility(["//python"])

def python_proto_library(*, name, proto, **kwargs):
    """Generates the Python modules of a `protobuf_library` and of every library it imports."""
    py_proto_library(name = name, deps = [proto], **kwargs)
