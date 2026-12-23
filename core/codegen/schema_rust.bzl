"""The Rust crate macro shared by the schema codegen rules of thrift, capnproto and flatbuffers."""

load("@rules_rust//rust:defs.bzl", "rust_library")

visibility(["//capnproto/private", "//flatbuffers/private", "//thrift/private"])

def schema_rust_module(rule, path, module):
    """Returns module, the Rust module rule generates from the schema at path, and fails when it is not a Rust identifier."""
    if module[:1].isdigit() or not module.replace("_", "a").isalnum():
        fail(rule + ": " + path + " generates module " + module + ", which is not a Rust identifier; rename the schema")
    return module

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
        **srcs_attrs,
    )
    rust_library(**({
        "crate_name": (crate_name or name).replace("-", "_"),
        "crate_root": None,
        "edition": "2021",
        "rustc_flags": ["--cap-lints=allow"],
    } | kwargs | {
        "deps": [runtime] + (deps or []) + kwargs.get("deps", []),
        "name": name,
        "srcs": [":" + generated] + kwargs.get("srcs", []),
    }))
