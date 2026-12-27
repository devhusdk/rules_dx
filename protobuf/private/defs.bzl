"""The Protocol Buffers macro with its check targets."""

load("@protobuf//bazel:proto_library.bzl", "proto_library")
load("//core:wrapper.bzl", "dx_declare_library")
load("//protobuf/private/quality:checks.bzl", "PROTOBUF_CHECKS")
load("//tools/docs/protobuf:aspect.bzl", "protobuf_library_docs")

visibility(["//protobuf"])

def protobuf_library(name, **kwargs):
    """Declares a proto_library with these attributes and the check targets of its .proto files."""
    dx_declare_library(proto_library, name = name, checks = PROTOBUF_CHECKS, outputs = {"docs": protobuf_library_docs}, **kwargs)
