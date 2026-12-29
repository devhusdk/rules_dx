"""FlatBuffers Rust crates generated from its schemas."""

load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_crate_file", "codegen_library_providers")
load("//core/codegen:schema_rust.bzl", "SCHEMA_RUST_ATTRS", "schema_rust_crate_info", "schema_rust_crates", "schema_rust_includes", "schema_rust_library", "schema_rust_module", "schema_rust_modules", "schema_rust_reexports")
load(":codegen.bzl", "FLATC_ATTRS", "run_flatc")
load(":providers.bzl", "FlatBuffersInfo")

visibility(["//flatbuffers", "//flatbuffers/tests"])

def _rust_module(path):
    return schema_rust_module("flatbuffers_rust_library", path, path.rpartition("/")[2].removesuffix(".fbs") + "_generated")

def _rust_srcs_impl(ctx):
    info = ctx.attr.library[FlatBuffersInfo]
    check_schema_imports(ctx, "flatbuffers", [info])
    crates = schema_rust_crates(ctx, "flatbuffers_rust_library", info)
    modules = schema_rust_modules(ctx, "flatbuffers_rust_library", info, _rust_module)
    if not modules and not crates:
        fail("flatbuffers_rust_library " + str(ctx.label) + ": " + str(ctx.attr.library.label) + " owns no schemas")
    out_subdir = ctx.label.name + "_fbs_rs"
    generated = [ctx.actions.declare_file(out_subdir + "/" + module + ".rs") for module in modules.values()]
    if generated:
        extern_modules = [
            struct(staged = include.staged, module = include.crate + "::" + _rust_module(include.path))
            for include in schema_rust_includes(info, crates, modules)
        ] + [
            struct(staged = schema.staged, module = "crate::" + modules[schema.path])
            for schema in info.direct_imports
        ]
        run_flatc(ctx, info, ["--rust"], info.direct_imports, generated, "FlatcRust", "flatc --rust " + str(ctx.attr.library.label), extern_modules = extern_modules)
    lib = ctx.actions.declare_file(out_subdir + "/lib.rs")
    ctx.actions.write(lib, "".join(["pub mod {0};\npub use {0}::*;\n".format(module) for module in modules.values()]) + schema_rust_reexports(crates))
    return [
        DefaultInfo(files = depset([lib] + generated)),
        dx_quality_sources([], [], str(ctx.label)),
        schema_rust_crate_info(ctx, modules, crates),
    ] + codegen_library_providers(ctx, "flatbuffers", "rust", [codegen_crate_file(f) for f in generated])

_flatbuffers_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs flatc --rust over the schemas a library owns and writes the crate root.",
    attrs = {
        "library": attr.label(providers = [FlatBuffersInfo], mandatory = True, doc = "flatbuffers_library whose schemas the crate owns."),
    } | SCHEMA_RUST_ATTRS | FLATC_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def flatbuffers_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """Rust crate for one flatbuffers_library, with a module per schema. deps has the flatbuffers_rust_library of each dep of library."""
    schema_rust_library(_flatbuffers_rust_srcs, {"flatbuffers": Label("//flatbuffers:runtime_rust")}, name, library, crate_name, deps, codegen_path, kwargs)
