"""Cap'n Proto C++, Rust and Java code generation from the pinned source archives."""

load("//core:resources.bzl", "dx_tiny_resources")
load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_tree_file")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load("//core/codegen:schema_rust.bzl", "schema_rust_library")
load("//core/testing:providers.bzl", "display_label")
load(":providers.bzl", "CapnprotoInfo")

visibility(["//capnproto", "//capnproto/tests"])

_COMPILER_ATTRS = {
    "_capnp": attr.label(default = Label("@dx_prebuilt//:capnp"), executable = True, cfg = "exec"),
}

_CC_RUNTIME = Label("@dx_capnproto//src/capnp:capnp_runtime")

_JAVA_RUNTIME = Label("//capnproto:runtime_java")

def _run_capnp(ctx, schemas, plugin, out_dir, outputs, mnemonic):
    args = ctx.actions.args()
    args.add("compile")
    args.add("--no-standard-import")
    args.add_all(schemas.stage_roots, before_each = "-I")
    args.add("--src-prefix", schemas.stage_root)
    args.add("-o" + plugin.path + ":" + out_dir)
    args.add_all(schemas.direct_staged)
    ctx.actions.run(
        executable = ctx.executable._capnp,
        toolchain = None,
        tools = [plugin],
        inputs = schemas.staged,
        outputs = outputs,
        arguments = [args],
        mnemonic = mnemonic,
        progress_message = "capnp compile -o" + plugin.basename + " %{label}",
    )

def _generate_cc(ctx, target, schemas):
    pkg = target.label.package
    subdir = target.label.name + "_capnp_cc"
    out_root = ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + subdir
    headers = [ctx.actions.declare_file(subdir + "/" + src.short_path + ".h") for src in schemas.direct_srcs]
    sources = [ctx.actions.declare_file(subdir + "/" + src.short_path + ".c++") for src in schemas.direct_srcs]
    _run_capnp(ctx, schemas, ctx.executable._capnpc_cxx, out_root, headers + sources, "CapnpCpp")
    return struct(srcs = sources, hdrs = headers, includes = [out_root], quote_includes = [out_root])

_cc_aspect = schema_cc_aspect(
    info = CapnprotoInfo,
    generate = _generate_cc,
    attrs = _COMPILER_ATTRS | {
        "_capnpc_cxx": attr.label(default = Label("@dx_capnproto//src/capnp:capnpc-c++"), executable = True, cfg = "exec"),
    },
    runtime = _CC_RUNTIME,
    copts = ["-std=c++17"],
)

capnproto_cc_library = schema_cc_library(
    kind = "capnp",
    info = CapnprotoInfo,
    cc_aspect = _cc_aspect,
    runtime = _CC_RUNTIME,
    doc = "C++ code and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect.",
)

def _generate_java(ctx, _target, schemas, path):
    tree = ctx.actions.declare_directory(path)
    _run_capnp(ctx, schemas, ctx.executable._capnpc_java, tree.path, [tree], "CapnpJava")
    return [tree]

_java_aspect = schema_java_aspect(
    info = CapnprotoInfo,
    generate = _generate_java,
    attrs = _COMPILER_ATTRS | {
        "_capnpc_java": attr.label(default = Label("@dx_capnproto_java//:capnpc-java"), executable = True, cfg = "exec"),
    },
    runtime = _JAVA_RUNTIME,
    subdir = "_capnp_java",
    mnemonic = "CapnpJava",
)

capnproto_java_library = schema_java_library(
    kind = "capnp",
    info = CapnprotoInfo,
    java_aspect = _java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for capnproto_library schemas. Each library is generated and compiled once, by its own aspect. Every schema needs the $Java.package annotation from /capnp/java.capnp.",
)

CapnpRustCrateInfo = provider(
    doc = "The Rust crate generated for one capnproto_library.",
    fields = {
        "crate_name": "string: the crate name dependents import.",
        "library": "string: label of the capnproto_library the crate was generated from.",
        "schemas": "List[string]: import paths of the schemas the crate owns.",
    },
)

def _module_name(path):
    stem = path.rpartition("/")[2]
    if not stem.endswith(".capnp") or len(stem) == len(".capnp"):
        fail("capnproto_rust_library: " + path + " is not a .capnp schema")
    return stem[:-len(".capnp")].replace("-", "_") + "_capnp"

def _rust_srcs_impl(ctx):
    info = ctx.attr.library[CapnprotoInfo]
    crates = {dep[CapnpRustCrateInfo].library: dep[CapnpRustCrateInfo] for dep in ctx.attr.crate_deps}
    for direct in info.direct_deps:
        if direct not in crates:
            fail(
                "capnproto_rust_library " + display_label(ctx.label) + ": " + display_label(ctx.attr.library.label) +
                " depends on " + direct + ", which has no capnproto_rust_library in deps. Rust sees only " +
                "direct dependencies, so add a capnproto_rust_library of " + direct + " to deps",
            )
    if not info.direct_srcs:
        fail("capnproto_rust_library " + display_label(ctx.label) + ": " + display_label(ctx.attr.library.label) + " owns no schemas")
    modules = {}
    for src in info.direct_srcs:
        module = _module_name(src.short_path)
        if module in modules.values():
            fail(
                "capnproto_rust_library " + display_label(ctx.label) + ": two schemas of " + display_label(ctx.attr.library.label) +
                " generate module " + module + "; rename one or split the library",
            )
        modules[src.short_path] = module
    out_subdir = ctx.label.name + "_capnp_rs"
    generated = []
    for src in info.direct_srcs:
        dirname = src.short_path.rpartition("/")[0]
        generated.append(ctx.actions.declare_file(out_subdir + "/" + (dirname + "/" if dirname else "") + modules[src.short_path] + ".rs"))
    lib = ctx.actions.declare_file(out_subdir + "/lib.rs")
    check_schema_imports(ctx, "capnp", [info])
    pkg = ctx.label.package
    out_dir = ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + out_subdir
    args = ctx.actions.args()
    args.add("capnpc_rust_dx")
    args.add("--capnp", ctx.executable._capnp)
    args.add("--root", info.stage_root)
    args.add_all(info.stage_roots, before_each = "--import-path")
    args.add("--out", out_dir)
    for src in info.direct_srcs:
        args.add("--own", src.short_path)
    for dep in crates.values():
        for path in dep.schemas:
            args.add("--provide", path + "=" + dep.crate_name)
    ctx.actions.run(
        executable = ctx.executable._capnpc_rust_dx,
        toolchain = None,
        tools = [ctx.executable._capnp],
        inputs = info.staged,
        outputs = generated + [lib],
        arguments = [args],
        mnemonic = "CapnpRust",
        resource_set = dx_tiny_resources,
        progress_message = "capnp compile --rust " + display_label(ctx.attr.library.label),
    )
    return [
        DefaultInfo(files = depset([lib] + generated)),
        dx_quality_sources([], [], str(ctx.label)),
        CapnpRustCrateInfo(
            crate_name = ctx.attr.crate_name,
            library = str(ctx.attr.library.label),
            schemas = [src.short_path for src in info.direct_srcs],
        ),
    ] + codegen_library_providers(ctx, "capnp", "rust", [codegen_tree_file(f) for f in generated])

_capnp_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs capnp and capnpc over one capnproto_library and writes its crate sources.",
    attrs = {
        "crate_deps": attr.label_list(
            providers = [CapnpRustCrateInfo],
            doc = "NAME_generated targets of the capnproto_rust_library of every direct capnp dep.",
        ),
        "crate_name": attr.string(mandatory = True),
        "library": attr.label(
            providers = [CapnprotoInfo],
            mandatory = True,
            doc = "capnproto_library whose schemas the crate owns.",
        ),
        "_capnpc_rust_dx": attr.label(default = Label("@dx_prebuilt//dx:capnpc_rust_dx"), executable = True, cfg = "exec"),
    } | _COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def capnproto_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """Rust crate for one capnproto_library."""
    crate = (crate_name or name).replace("-", "_")
    schema_rust_library(_capnp_rust_srcs, Label("//capnproto:runtime_rust"), name, library, crate, deps, codegen_path, kwargs, {
        "crate_deps": [str(native.package_relative_label(dep)) + "_generated" for dep in deps or []],
        "crate_name": crate,
    })
