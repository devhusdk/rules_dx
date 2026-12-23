"""FlatBuffers C++, Rust and Java code generation (flatc from the pinned source archive)."""

load("//core:stage.bzl", "check_schema_imports", "schema_out_dir", "schema_root")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_tree_file")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load("//core/codegen:schema_rust.bzl", "schema_rust_library", "schema_rust_module")
load(":defs.bzl", "FlatBuffersInfo", "resolve_root")

visibility(["//flatbuffers", "//flatbuffers/tests"])

_COMPILER_ATTRS = {
    "_flatc": attr.label(default = Label("@dx_prebuilt//:flatc"), executable = True, cfg = "exec"),
}

_JAVA_RUNTIME = Label("//flatbuffers:runtime_java")

def _run_flatc(ctx, schemas, flags, own, outputs, mnemonic, progress_message, include_root = []):
    args = ctx.actions.args()
    args.add_all(schemas.transitive_imports, map_each = schema_root, uniquify = True, before_each = "-I")
    args.add_all(flags)
    args.add_all("--include-root", include_root, map_each = schema_root, uniquify = True)
    args.add_all("-o", outputs[:1], map_each = schema_out_dir, expand_directories = False)
    args.add_all([entry.staged for entry in own])
    ctx.actions.run(
        executable = ctx.executable._flatc,
        toolchain = None,
        inputs = schemas.staged,
        outputs = outputs,
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = mnemonic,
        progress_message = progress_message,
    )

def _generate_cc(ctx, target, schemas):
    subdir = target.label.name + ("_fbs_obj" if ctx.attr.gen_object_api else "_fbs")
    flags = ["--cpp", "--keep-prefix"] + (["--gen-object-api"] if ctx.attr.gen_object_api else [])
    headers = []
    schemas_by_dir = {}
    headers_by_dir = {}
    for schema in schemas.direct_imports:
        header = ctx.actions.declare_file(subdir + "/" + schema.path.removesuffix("." + schema.file.extension) + "_generated.h")
        headers.append(header)
        schemas_by_dir.setdefault(header.dirname, []).append(schema)
        headers_by_dir.setdefault(header.dirname, []).append(header)
    for out_dir, own in schemas_by_dir.items():
        _run_flatc(ctx, schemas, flags, own, headers_by_dir[out_dir], "FlatcCpp", "flatc --cpp " + str(target.label), include_root = own)
    pkg = target.label.package
    return struct(srcs = [], hdrs = headers, includes = [], quote_includes = [ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + subdir])

flatbuffers_cc_aspect = schema_cc_aspect(
    info = FlatBuffersInfo,
    generate = _generate_cc,
    attrs = _COMPILER_ATTRS | {"gen_object_api": attr.bool(default = False)},
)

flatbuffers_cc_library = schema_cc_library(
    kind = "flatbuffers",
    info = FlatBuffersInfo,
    cc_aspect = flatbuffers_cc_aspect,
    runtime = Label("@dx_flatbuffers//:runtime_cc"),
    doc = "C++ headers and runtime for flatbuffers_library schemas. Each library's headers are generated once, by its own aspect.",
    attrs = {"gen_object_api": attr.bool(default = False, doc = "Also generate the object API (--gen-object-api).")},
)

def _generate_java(ctx, target, schemas, path):
    tree = ctx.actions.declare_directory(path)
    _run_flatc(ctx, schemas, ["--java"], schemas.direct_imports, [tree], "FlatcJava", "flatc --java " + str(target.label))
    return [tree]

flatbuffers_java_aspect = schema_java_aspect(
    info = FlatBuffersInfo,
    generate = _generate_java,
    attrs = _COMPILER_ATTRS,
    runtime = _JAVA_RUNTIME,
    subdir = "_fbs_java",
    mnemonic = "FlatcJava",
)

flatbuffers_java_library = schema_java_library(
    kind = "flatbuffers",
    info = FlatBuffersInfo,
    java_aspect = flatbuffers_java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for flatbuffers_library schemas. Each library is generated and compiled once, by its own aspect.",
)

def _rust_srcs_impl(ctx):
    info = ctx.attr.library[FlatBuffersInfo]
    root = resolve_root("flatbuffers_rust_library", ctx.label, ctx.attr.library, ctx.file.root)
    module = schema_rust_module("flatbuffers_rust_library", root.short_path, root.basename.removesuffix("." + root.extension) + "_generated")
    check_schema_imports(ctx, "flatbuffers", [info])
    generated = ctx.actions.declare_file(ctx.label.name + "_fbs_rs/" + module + ".rs")
    schema = info.direct_imports[info.direct_srcs.index(root)]
    _run_flatc(ctx, info, ["--rust", "--gen-all"], [schema], [generated], "FlatcRust", "flatc --rust " + root.short_path)
    lib = ctx.actions.declare_file(ctx.label.name + "_fbs_rs/lib.rs")
    ctx.actions.write(lib, "pub mod {0};\npub use {0}::*;\n".format(module))
    return [
        DefaultInfo(files = depset([lib, generated])),
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "flatbuffers", "rust", [codegen_tree_file(generated)])

_flatbuffers_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs flatc --rust --gen-all on one root schema and writes the crate root.",
    attrs = {
        "library": attr.label(
            providers = [FlatBuffersInfo],
            mandatory = True,
            doc = "flatbuffers_library owning the root schema.",
        ),
        "root": attr.label(
            allow_single_file = [".fbs"],
            doc = "Root schema, one of the library's srcs. Optional when the library owns exactly one.",
        ),
    } | _COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def flatbuffers_rust_library(name, library, crate_name = None, deps = None, root = None, codegen_path = None, **kwargs):
    """Rust crate for one root schema and its include closure."""
    schema_rust_library(_flatbuffers_rust_srcs, Label("//flatbuffers:runtime_rust"), name, library, crate_name, deps, codegen_path, kwargs, {"root": root})
