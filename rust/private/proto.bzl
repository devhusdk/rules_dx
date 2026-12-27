"""Rust crates that prost and tonic generate from Protocol Buffers schemas."""

load("@rules_rust//extensions/prost:defs.bzl", "rust_prost_library", "rust_prost_transform")

visibility(["//rust"])

def rust_proto_library(*, name, proto, **kwargs):
    """Generates one Rust crate with the messages and gRPC services of a `protobuf_library`."""
    rust_prost_library(name = name, proto = proto, **kwargs)

def rust_proto_transform(*, name, **kwargs):
    """Changes the crate generated for each `protobuf_library` that lists this target in `data`: its name, sources, deps or generator options."""
    rust_prost_transform(name = name, **kwargs)
