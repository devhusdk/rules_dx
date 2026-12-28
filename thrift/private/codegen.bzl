"""Thrift C++ and Java code generation from the pinned thrift compiler."""

load("//core:stage.bzl", "schema_out_dir", "schema_root")
load("//core/codegen:schema.bzl", "schema_cc_aspect", "schema_cc_library", "schema_java_aspect", "schema_java_library")
load(":providers.bzl", "ThriftInfo")

visibility(["//thrift", "//thrift/tests"])

THRIFT_COMPILER_ATTRS = {
    "_thrift": attr.label(default = Label("@dx_prebuilt//:thrift"), executable = True, cfg = "exec"),
}

_CC_RUNTIME = Label("@dx_thrift//:cpp_runtime")

_JAVA_RUNTIME = Label("@dx_thrift//:java_runtime")

def _include_prefix(include):
    return "include_prefix:" + include.staged.path + "=" + include.crate

def run_thrift(ctx, schemas, generator, schema, output, mnemonic, includes = []):
    """Runs the Thrift compiler for one schema with the given generator."""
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
        run_thrift(ctx, schemas, generator, schema, tree, mnemonic)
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
    attrs = THRIFT_COMPILER_ATTRS,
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
    attrs = THRIFT_COMPILER_ATTRS,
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
