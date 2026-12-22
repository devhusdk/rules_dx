"""The Rust crate macro shared by the schema codegen rules of thrift, capnproto and flatbuffers."""

load("@rules_rust//rust:defs.bzl", "rust_library")
load(":codegen.bzl", "codegen_rust_library_kwargs")

visibility(["//capnproto/private", "//flatbuffers/private", "//thrift/private"])

def schema_rust_library(srcs_rule, runtime, name, library, crate_name, deps, codegen_path, kwargs, srcs_attrs = {}):
    """Declares NAME_generated, the crate sources srcs_rule generates from library with srcs_attrs, and the rust_library compiling them against runtime."""
    generated = name + "_generated"
    srcs_rule(
        name = generated,
        library = library,
        codegen_path = codegen_path,
        tags = kwargs.get("tags"),
        testonly = kwargs.get("testonly"),
        visibility = kwargs.get("visibility"),
        **srcs_attrs
    )
    rust_library(**codegen_rust_library_kwargs(name, ":" + generated, crate_name, [runtime], deps or [], kwargs))
