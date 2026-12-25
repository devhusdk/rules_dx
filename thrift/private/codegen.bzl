"""Thrift C++, Rust and Java code generation from the pinned thrift compiler."""

load("//core:stage.bzl", "check_schema_imports", "schema_out_dir", "schema_root")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_tree_file")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load("//core/codegen:schema_rust.bzl", "SCHEMA_RUST_ATTRS", "schema_rust_crate_info", "schema_rust_crates", "schema_rust_includes", "schema_rust_library", "schema_rust_module", "schema_rust_modules", "schema_rust_reexports")
load(":providers.bzl", "ThriftInfo")

visibility(["//thrift", "//thrift/tests"])

_COMPILER_ATTRS = {
    "_thrift": attr.label(default = Label("@dx_prebuilt//:thrift"), executable = True, cfg = "exec"),
}

_CC_RUNTIME = Label("@dx_thrift//:cpp_runtime")

_JAVA_RUNTIME = Label("@dx_thrift//:java_runtime")

# Why: thrift --gen rs writes uuid::Uuid for a uuid field, and only the uuid crate of the runtime has the type its protocols take.
_RUST_RUNTIMES = {
    "thrift": Label("@dx_thrift//:rust_runtime"),
    "uuid": Label("@dx_thrift_crates//uuid"),
}

def _include_prefix(include):
    return "include_prefix:" + include.staged.path + "=" + include.crate

def _run_thrift(ctx, schemas, generator, schema, output, mnemonic, includes = []):
    args = ctx.actions.args()
    if includes:
        args.add_joined("--gen", includes, map_each = _include_prefix, join_with = ",", format_joined = generator + ":%s")
    else:
        args.add("--gen", generator)
    args.add_all(schemas.transitive_imports, map_each = schema_root, uniquify = True, before_each = "-I")
    args.add_all("-out", [output], map_each = schema_out_dir, expand_directories = False)
    args.add(schema.staged)
    ctx.actions.run(
        executable = ctx.executable._thrift,
        toolchain = None,
        inputs = schemas.staged,
        outputs = [output],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = mnemonic,
        progress_message = "thrift --gen " + generator + " " + schema.path,
    )

def _generate_trees(ctx, schemas, generator, subdir, mnemonic):
    trees = []
    for schema in schemas.direct_imports:
        tree = ctx.actions.declare_directory(subdir + "/" + schema.path)
        _run_thrift(ctx, schemas, generator, schema, tree, mnemonic)
        trees.append(tree)
    return trees

def _generate_cc(ctx, target, schemas):
    trees = _generate_trees(ctx, schemas, "cpp:no_skeleton", target.label.name + "_thrift_cc", "ThriftCpp")
    return struct(srcs = trees, hdrs = trees, includes = [tree.path for tree in trees], quote_includes = [])

def _cc_header(path):
    return path.rpartition("/")[2].removesuffix(".thrift") + "_types.h"

thrift_cc_aspect = schema_cc_aspect(
    info = ThriftInfo,
    generate = _generate_cc,
    attrs = _COMPILER_ATTRS,
    runtime = _CC_RUNTIME,
    copts = ["-w"],
)

thrift_cc_library = schema_cc_library(
    kind = "thrift",
    info = ThriftInfo,
    cc_aspect = thrift_cc_aspect,
    runtime = _CC_RUNTIME,
    doc = "C++ code and runtime for thrift_library schemas. Each library is generated and compiled once, by its own aspect.",
    header = _cc_header,
)

def _generate_java(ctx, _target, schemas, path):
    return _generate_trees(ctx, schemas, "java:generated_annotations=suppress", path, "ThriftJava")

thrift_java_aspect = schema_java_aspect(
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
    java_aspect = thrift_java_aspect,
    runtime = _JAVA_RUNTIME,
    doc = "Java classes and runtime for thrift_library schemas. Each library is generated and compiled once, by its own aspect.",
)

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
        _run_thrift(ctx, schemas, "rs", schema, out, "ThriftRust", includes)
    return [
        DefaultInfo(files = depset(generated)),
        dx_quality_sources([], [], str(ctx.label)),
        schema_rust_crate_info(ctx, modules, crates),
    ] + codegen_library_providers(ctx, "thrift", "rust", [codegen_tree_file(f) for f in generated])

_thrift_rust_srcs = rule(
    implementation = _rust_srcs_impl,
    doc = "Runs thrift --gen rs over the schemas a library owns and writes the crate root.",
    attrs = {
        "library": attr.label(providers = [ThriftInfo], mandatory = True, doc = "thrift_library whose schemas the crate owns."),
    } | SCHEMA_RUST_ATTRS | _COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
)

def thrift_rust_library(name, library, crate_name = None, deps = None, codegen_path = None, **kwargs):
    """Rust crate for one thrift_library, with a module per schema. deps has the thrift_rust_library of each dep of library, and may have other crates."""
    schema_rust_library(_thrift_rust_srcs, _RUST_RUNTIMES, name, library, crate_name, deps, codegen_path, kwargs)
