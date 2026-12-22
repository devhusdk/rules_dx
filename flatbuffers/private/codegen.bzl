"""FlatBuffers C++, Rust and Java code generation (flatc from the pinned source archive)."""

load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_tree_file")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load("//core/codegen:schema_rust.bzl", "schema_rust_library")
load(":defs.bzl", "FlatBuffersInfo", "resolve_root")

visibility(["//flatbuffers", "//flatbuffers/tests"])

_COMPILER_ATTRS = {
    "_flatc": attr.label(default = Label("@dx_prebuilt//:flatc"), executable = True, cfg = "exec"),
}

_JAVA_RUNTIME = Label("//flatbuffers:runtime_java")

def _run_flatc(ctx, schemas, flags, staged, out_dir, outputs, mnemonic, progress_message):
    args = ctx.actions.args()
    args.add_all(schemas.stage_roots, before_each = "-I")
    args.add_all(flags)
    args.add("-o", out_dir)
    args.add_all(staged)
    ctx.actions.run(
        executable = ctx.executable._flatc,
        toolchain = None,
        inputs = schemas.staged,
        outputs = outputs,
        arguments = [args],
        mnemonic = mnemonic,
        progress_message = progress_message,
    )

def _generate_cc(ctx, target, schemas):
    subdir = target.label.name + ("_fbs_obj" if ctx.attr.gen_object_api else "_fbs")
    flags = ["--cpp", "--keep-prefix", "--include-root", schemas.stage_root] + (["--gen-object-api"] if ctx.attr.gen_object_api else [])
    headers = []
    staged_by_dir = {}
    headers_by_dir = {}
    for src, staged in zip(schemas.direct_srcs, schemas.direct_staged):
        header = ctx.actions.declare_file(subdir + "/" + src.short_path[:-len("." + src.extension)] + "_generated.h")
        headers.append(header)
        staged_by_dir.setdefault(header.dirname, []).append(staged)
        headers_by_dir.setdefault(header.dirname, []).append(header)
    for out_dir, staged in staged_by_dir.items():
        _run_flatc(ctx, schemas, flags, staged, out_dir, headers_by_dir[out_dir], "FlatcCpp", "flatc --cpp " + str(target.label))
    pkg = target.label.package
    return struct(srcs = [], hdrs = headers, includes = [], quote_includes = [ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + subdir])

_cc_aspect = schema_cc_aspect(
    info = FlatBuffersInfo,
    generate = _generate_cc,
    attrs = _COMPILER_ATTRS | {"gen_object_api": attr.bool(default = False)},
)

flatbuffers_cc_library = schema_cc_library(
    kind = "flatbuffers",
    info = FlatBuffersInfo,
    cc_aspect = _cc_aspect,
    runtime = Label("@dx_flatbuffers//:runtime_cc"),
    doc = "C++ headers and runtime for flatbuffers_library schemas. Each library's headers are generated once, by its own aspect.",
    attrs = {"gen_object_api": attr.bool(default = False, doc = "Also generate the object API (--gen-object-api).")},
)

def _generate_java(ctx, target, schemas, path):
    tree = ctx.actions.declare_directory(path)
    _run_flatc(ctx, schemas, ["--java"], schemas.direct_staged, tree.path, [tree], "FlatcJava", "flatc --java " + str(target.label))
    return [tree]

_java_aspect = schema_java_aspect(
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
    java_aspect = _java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for flatbuffers_library schemas. Each library is generated and compiled once, by its own aspect.",
)

_RUST_IDENTIFIER_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"

def _is_rust_identifier(text):
    return text != "" and not text[0].isdigit() and len([c for c in text.elems() if c not in _RUST_IDENTIFIER_CHARS]) == 0

def _rust_srcs_impl(ctx):
    info = ctx.attr.library[FlatBuffersInfo]
    root = resolve_root("flatbuffers_rust_library", ctx.label, ctx.attr.library, ctx.file.root)
    base = root.basename[:-len("." + root.extension)]
    if not _is_rust_identifier(base):
        fail("flatbuffers_rust_library {}: root schema {} names Rust module {}_generated, which is no Rust identifier; rename the schema".format(ctx.label, root.short_path, base))
    check_schema_imports(ctx, "flatbuffers", [info])
    generated = ctx.actions.declare_file(ctx.label.name + "_fbs_rs/" + base + "_generated.rs")
    staged = info.direct_staged[info.direct_srcs.index(root)]
    _run_flatc(ctx, info, ["--rust", "--gen-all"], [staged], generated.dirname, [generated], "FlatcRust", "flatc --rust " + root.short_path)
    lib = ctx.actions.declare_file(ctx.label.name + "_fbs_rs/lib.rs")
    ctx.actions.write(lib, "pub mod {0}_generated;\npub use {0}_generated::*;\n".format(base))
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
