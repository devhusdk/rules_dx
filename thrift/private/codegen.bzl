"""Thrift C++, Rust and Java code generation from the pinned thrift compiler."""

load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_tree_file")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load("//core/codegen:schema_rust.bzl", "schema_rust_library")
load(":defs.bzl", "ThriftInfo")

visibility(["//thrift", "//thrift/tests"])

_COMPILER_ATTRS = {
    "_thrift": attr.label(default = Label("@dx_prebuilt//:thrift"), executable = True, cfg = "exec"),
}

_CC_RUNTIME = Label("@dx_thrift//:cpp_runtime")

_JAVA_RUNTIME = Label("@dx_thrift//:java_runtime")

def _run_thrift(ctx, schemas, generator, path, staged, out_dir, output, mnemonic):
    args = ctx.actions.args()
    args.add("--gen", generator)
    args.add_all(schemas.stage_roots, before_each = "-I")
    args.add("-out", out_dir)
    args.add(staged)
    ctx.actions.run(
        executable = ctx.executable._thrift,
        toolchain = None,
        inputs = schemas.staged,
        outputs = [output],
        arguments = [args],
        mnemonic = mnemonic,
        progress_message = "thrift --gen " + generator + " " + path,
    )

def _generate_trees(ctx, schemas, generator, subdir, mnemonic):
    trees = []
    for src, staged in zip(schemas.direct_srcs, schemas.direct_staged):
        tree = ctx.actions.declare_directory(subdir + "/" + src.short_path)
        _run_thrift(ctx, schemas, generator, src.short_path, staged, tree.path, tree, mnemonic)
        trees.append(tree)
    return trees

def _generate_cc(ctx, target, schemas):
    trees = _generate_trees(ctx, schemas, "cpp:no_skeleton", target.label.name + "_thrift_cc", "ThriftCpp")
    return struct(srcs = trees, hdrs = trees, includes = [tree.path for tree in trees], quote_includes = [])

_cc_aspect = schema_cc_aspect(
    info = ThriftInfo,
    generate = _generate_cc,
    attrs = _COMPILER_ATTRS,
    runtime = _CC_RUNTIME,
    copts = ["-std=c++17", "-w"],
)

thrift_cc_library = schema_cc_library(
    kind = "thrift",
    info = ThriftInfo,
    cc_aspect = _cc_aspect,
    runtime = _CC_RUNTIME,
    doc = "C++ code and runtime for thrift_library schemas. Each library is generated and compiled once, by its own aspect.",
)

def _generate_java(ctx, _target, schemas, path):
    return _generate_trees(ctx, schemas, "java:generated_annotations=suppress", path, "ThriftJava")

_java_aspect = schema_java_aspect(
    info = ThriftInfo,
    generate = _generate_java,
    attrs = _COMPILER_ATTRS,
    runtime = _JAVA_RUNTIME,
    subdir = "_thrift_java",
    mnemonic = "ThriftJava",
)

thrift_java_library = schema_java_library(
    kind = "thrift",
    info = ThriftInfo,
    java_aspect = _java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for thrift_library schemas. Each library is generated and compiled once, by its own aspect.",
)

def _rust_module(path):
    stem = path.rpartition("/")[2]
    if not stem.endswith(".thrift") or len(stem) == len(".thrift"):
        fail("thrift_rust_library: " + path + " is not a .thrift schema")
    name = stem[:-len(".thrift")]
    module = name[0].lower() + "".join(["_" + c.lower() if c.isupper() else c for c in name[1:].elems()])
    module = module.replace("__", "_")
    if not (module[0].isalpha() or module[0] == "_") or not module.replace("_", "a").isalnum():
        fail("thrift_rust_library: " + path + " generates module " + module + ", which is not a Rust identifier; rename the schema")
    return module

def _rust_srcs_impl(ctx):
    schemas = ctx.attr.library[ThriftInfo]
    check_schema_imports(ctx, "thrift", [schemas])
    modules = {}
    for schema in schemas.transitive_imports.to_list():
        module = _rust_module(schema.path)
        if module in modules:
            fail("thrift_rust_library " + str(ctx.label) + ": two schemas generate module " + module + "; rename one")
        modules[module] = schema
    if not modules:
        fail("thrift_rust_library " + str(ctx.label) + ": " + str(ctx.attr.library.label) + " owns no schemas")
    out_subdir = ctx.label.name + "_thrift_rs"
    lib = ctx.actions.declare_file(out_subdir + "/lib.rs")
    ctx.actions.write(lib, "".join(["pub mod " + m + ";\n" for m in sorted(modules)]))
    generated = [lib]
    for module, schema in modules.items():
        out = ctx.actions.declare_file(out_subdir + "/" + module + ".rs")
        generated.append(out)
        _run_thrift(ctx, schemas, "rs", schema.path, schema.staged, out.dirname, out, "ThriftRust")
    return [
        DefaultInfo(files = depset(generated)),
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "thrift", "rust", [codegen_tree_file(f) for f in generated])

_thrift_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs thrift --gen rs over the schemas of a library and their includes.",
    attrs = {
        "library": attr.label(providers = [ThriftInfo], mandatory = True, doc = "thrift_library to generate Rust for."),
    } | _COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def thrift_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """One Rust crate with a module per schema of the library and everything it includes."""
    schema_rust_library(_thrift_rust_srcs, Label("@dx_thrift//:rust_runtime"), name, library, crate_name, deps, codegen_path, kwargs)
