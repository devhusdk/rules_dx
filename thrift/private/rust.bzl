"""Thrift Rust crates generated from its schemas."""

load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_crate_file", "codegen_library_providers")
load("//core/codegen:schema_rust.bzl", "SCHEMA_RUST_ATTRS", "schema_rust_crate_info", "schema_rust_crates", "schema_rust_includes", "schema_rust_library", "schema_rust_module", "schema_rust_modules", "schema_rust_reexports")
load(":codegen.bzl", "THRIFT_COMPILER_ATTRS", "run_thrift")
load(":providers.bzl", "ThriftInfo")

visibility(["//thrift", "//thrift/tests"])

# Why: thrift --gen rs writes uuid::Uuid for a uuid field, and only the uuid crate of the runtime has the type its protocols take.
_RUST_RUNTIMES = {
    "thrift": Label("//thrift:runtime_rust"),
    "uuid": Label("@dx_thrift_crates//uuid"),
}

def _rust_module(path):
    stem = path.rpartition("/")[2]
    if not stem.endswith(".thrift") or len(stem) == len(".thrift"):
        fail("thrift_rust_library: " + path + " is not a .thrift schema")
    name = stem[:-len(".thrift")]
    module = name[0].lower() + "".join(["_" + c.lower() if c.isupper() else c for c in name[1:].elems()])
    return schema_rust_module("thrift_rust_library", path, module.replace("__", "_"))

def _rust_srcs_impl(ctx):
    schemas = ctx.attr.library[ThriftInfo]
    check_schema_imports(ctx, "thrift", [schemas])
    crates = schema_rust_crates(ctx, "thrift_rust_library", schemas)
    modules = schema_rust_modules(ctx, "thrift_rust_library", schemas, _rust_module)
    if not modules and not crates:
        fail("thrift_rust_library " + str(ctx.label) + ": " + str(ctx.attr.library.label) + " owns no schemas")
    includes = schema_rust_includes(schemas, crates, modules)
    out_subdir = ctx.label.name + "_thrift_rs"
    lib = ctx.actions.declare_file(out_subdir + "/lib.rs")
    ctx.actions.write(lib, "".join(["pub mod " + name + ";\n" for name in sorted(modules.values())]) + schema_rust_reexports(crates))
    generated = [lib]
    for schema in schemas.direct_imports:
        out = ctx.actions.declare_file(out_subdir + "/" + modules[schema.path] + ".rs")
        generated.append(out)
        run_thrift(ctx, schemas, "rs", schema, out, "ThriftRust", includes)
    return [
        DefaultInfo(files = depset(generated)),
        dx_quality_sources([], [], str(ctx.label)),
        schema_rust_crate_info(ctx, modules, crates),
    ] + codegen_library_providers(ctx, "thrift", "rust", [codegen_crate_file(f) for f in generated])

_thrift_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs thrift --gen rs over the schemas a library owns and writes the crate root.",
    attrs = {
        "library": attr.label(providers = [ThriftInfo], mandatory = True, doc = "thrift_library whose schemas the crate owns."),
    } | SCHEMA_RUST_ATTRS | THRIFT_COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def thrift_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """Rust crate for one thrift_library, with a module per schema. deps has the thrift_rust_library of each dep of library, and may have other crates."""
    schema_rust_library(_thrift_rust_srcs, _RUST_RUNTIMES, name, library, crate_name, deps, codegen_path, kwargs)
