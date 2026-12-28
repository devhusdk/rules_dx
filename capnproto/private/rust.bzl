"""Cap'n Proto Rust crates generated from its schemas."""

load("//core:resources.bzl", "dx_tiny_resources")
load("//core:stage.bzl", "check_schema_imports", "schema_out_dir", "schema_root")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_tree_file")
load("//core/codegen:schema_rust.bzl", "SCHEMA_RUST_ATTRS", "schema_rust_crate_info", "schema_rust_crates", "schema_rust_library", "schema_rust_module", "schema_rust_modules")
load("//core/testing:providers.bzl", "display_label")
load(":codegen.bzl", "CAPNP_ATTRS")
load(":providers.bzl", "CapnprotoInfo")

visibility(["//capnproto", "//capnproto/tests"])

def _module_name(path):
    stem = path.rpartition("/")[2]
    if not stem.endswith(".capnp") or len(stem) == len(".capnp"):
        fail("capnproto_rust_library: " + path + " is not a .capnp schema")
    return schema_rust_module("capnproto_rust_library", path, stem.removesuffix(".capnp").replace("-", "_") + "_capnp")

def _rust_srcs_impl(ctx):
    info = ctx.attr.library[CapnprotoInfo]
    crates = schema_rust_crates(ctx, "capnproto_rust_library", info)
    if not info.direct_srcs:
        fail("capnproto_rust_library " + display_label(ctx.label) + ": " + display_label(ctx.attr.library.label) + " owns no schemas")
    modules = schema_rust_modules(ctx, "capnproto_rust_library", info, _module_name)
    out_subdir = ctx.label.name + "_capnp_rs"
    generated = []
    for src in info.direct_srcs:
        dirname = src.short_path.rpartition("/")[0]
        generated.append(ctx.actions.declare_file(out_subdir + "/" + (dirname + "/" if dirname else "") + modules[src.short_path] + ".rs"))
    lib = ctx.actions.declare_file(out_subdir + "/lib.rs")
    check_schema_imports(ctx, "capnp", [info])
    args = ctx.actions.args()
    args.add("capnpc_rust_dx")
    args.add("--capnp", ctx.executable._capnp)
    args.add_all("--root", info.direct_imports, map_each = schema_root, uniquify = True)
    args.add_all(info.transitive_imports, map_each = schema_root, uniquify = True, before_each = "--import-path")
    args.add_all("--out", [lib], map_each = schema_out_dir)
    for src in info.direct_srcs:
        args.add("--own", src.short_path)
    for dep in crates:
        for path in dep.schemas:
            args.add("--provide", path + "=" + dep.name)
    ctx.actions.run(
        executable = ctx.executable._capnpc_rust_dx,
        toolchain = None,
        tools = [ctx.executable._capnp],
        inputs = info.staged,
        outputs = generated + [lib],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "CapnpRust",
        resource_set = dx_tiny_resources,
        progress_message = "capnp compile --rust " + display_label(ctx.attr.library.label),
    )
    return [
        DefaultInfo(files = depset([lib] + generated)),
        dx_quality_sources([], [], str(ctx.label)),
        schema_rust_crate_info(ctx, modules),
    ] + codegen_library_providers(ctx, "capnp", "rust", [codegen_tree_file(f) for f in generated])

_capnp_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs capnp and capnpc over one capnproto_library and writes its crate sources.",
    attrs = {
        "library": attr.label(
            providers = [CapnprotoInfo],
            mandatory = True,
            doc = "capnproto_library whose schemas the crate owns.",
        ),
        "_capnpc_rust_dx": attr.label(default = Label("@dx_prebuilt//dx:capnpc_rust_dx"), executable = True, cfg = "exec"),
    } | SCHEMA_RUST_ATTRS | CAPNP_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def capnproto_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """Rust crate for one capnproto_library."""
    schema_rust_library(_capnp_rust_srcs, {"capnp": Label("//capnproto:runtime_rust")}, name, library, crate_name, deps, codegen_path, kwargs)
