"""Avro C++ and Java code generation from avro_library schemas."""

load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_srcjar")
load("//core/codegen:schema.bzl", "SchemaCcInfo", "schema_cc_aspect", "schema_cc_library")
load("//core/codegen:schema_java.bzl", "SCHEMA_JAVA_TOOLCHAIN", "schema_java_compile")
load("//core/quality:quality_tool.bzl", "quality_tool_executable")
load("//core/testing:providers.bzl", "display_label")
load(":providers.bzl", "AvroInfo")

visibility(["//avro", "//avro/tests"])

_COMPILER_ATTRS = {
    "_avro_union": attr.label(default = Label("@dx_prebuilt//:avro_union"), executable = True, cfg = "exec"),
}

def _unique_name(label):
    """Spells a label as an identifier no other label has, even in one case, so that names made from it stay distinct."""
    text = "%s//%s:%s" % (label.repo_name, label.package, label.name) if label.repo_name else "%s:%s" % (label.package, label.name)
    return "".join([
        char if char.isdigit() or (char.isalpha() and char.islower()) else "_%d_" % hash(char)
        for char in text.elems()
    ])

def _union(ctx, label, schemas, path, imported = depset()):
    union = ctx.actions.declare_file(path)
    args = ctx.actions.args()
    args.add(union)
    args.add_all(schemas)
    args.add_all(imported, before_each = "--import")
    ctx.actions.run(
        executable = ctx.executable._avro_union,
        inputs = depset(transitive = [schemas, imported]),
        outputs = [union],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "AvroUnion",
        toolchain = None,
        progress_message = "avro union " + str(label),
    )
    return union

def _import_spec(entry):
    return "%s=%s=%s" % (entry.schema.path, entry.include, entry.namespace)

def _generate_cc(ctx, target, schemas):
    pkg = target.label.package
    unique = _unique_name(target.label)
    subdir = target.label.name + "_avro_cc/"
    include = (pkg + "/" if pkg else "") + target.label.name + ".hh"
    namespace = ctx.rule.attr.cc_namespace
    imports = depset(order = "postorder", transitive = [dep[SchemaCcInfo].imports for dep in ctx.rule.attr.deps])
    imported = depset(transitive = [dep[AvroInfo].transitive_srcs for dep in ctx.rule.attr.deps])
    union = _union(ctx, target.label, depset(schemas.direct_srcs), "_avro_cc/" + unique + ".avsc", imported)
    header = ctx.actions.declare_file(subdir + include)
    args = ctx.actions.args()
    args.add("-i", union)
    args.add("-o", header)
    args.add("--guard", "DX_AVRO_" + unique.upper())
    if namespace:
        args.add("-n", namespace)
    args.add_all(imports, map_each = _import_spec, before_each = "--import")
    ctx.actions.run(
        executable = ctx.executable._avrogencpp,
        inputs = [union] + [entry.schema for entry in imports.to_list()],
        outputs = [header],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "AvroCpp",
        toolchain = None,
        progress_message = "avrogencpp " + str(target.label),
    )
    return struct(
        srcs = [],
        hdrs = [header],
        includes = [],
        quote_includes = [header.path.removesuffix("/" + include)],
        imports = [struct(schema = union, include = include, namespace = namespace)],
    )

avro_cc_aspect = schema_cc_aspect(
    info = AvroInfo,
    generate = _generate_cc,
    attrs = _COMPILER_ATTRS | {
        "_avrogencpp": attr.label(default = Label("@dx_avro_cpp//:avrogencpp"), executable = True, cfg = "exec"),
    },
)

avro_cc_library = schema_cc_library(
    kind = "avro",
    info = AvroInfo,
    cc_aspect = avro_cc_aspect,
    runtime = Label("@dx_avro_cpp//:avro_cpp"),
    doc = "C++ headers and runtime for avro_library schemas. Each library's header, <package>/<name>.hh, is generated once, by its own aspect, and includes the headers of its deps.",
    staged = False,
)

def _java_library_impl(ctx):
    schemas = depset(transitive = [dep[AvroInfo].transitive_srcs for dep in ctx.attr.deps])
    if not schemas:
        fail("avro_java_library " + display_label(ctx.label) + ": deps own no schemas")
    union = _union(ctx, ctx.label, schemas, "_avro_java/%s/%s.avsc" % (ctx.label.name, ctx.label.name))
    tree = ctx.actions.declare_directory(ctx.label.name + "_avro_java")
    args = ctx.actions.args()
    args.add_all(["compile", "schema", union, tree], expand_directories = False)
    ctx.actions.run(
        executable = quality_tool_executable(ctx.attr._avro_tools, "avro"),
        inputs = [union],
        outputs = [tree],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "AvroJava",
        toolchain = None,
        progress_message = "avro-tools compile schema " + str(ctx.label),
    )
    srcjar = codegen_srcjar(ctx, [tree], ctx.label.name + ".srcjar", "AvroJavaSrcjar")
    runtime = ctx.attr._runtime[JavaInfo]
    java_info = schema_java_compile(ctx, srcjar, ctx.label.name + ".jar", [runtime])
    return [
        DefaultInfo(files = depset([srcjar])),
        java_common.merge([java_info, runtime]),
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "avro", "java", srcjar)

avro_java_library = rule(
    implementation = _java_library_impl,
    doc = "Java classes for the schemas of avro_library deps and their imports, compiled once.",
    attrs = {
        "deps": attr.label_list(providers = [AvroInfo], doc = "avro_library targets to generate Java for."),
        "_avro_tools": attr.label(default = Label("//config:tool_avro")),
        "_runtime": attr.label(default = Label("//java/private/quality/tools:avro_tools_import"), providers = [JavaInfo]),
        "_zipper": attr.label(default = Label("@bazel_tools//tools/zip:zipper"), executable = True, cfg = "exec"),
    } | _COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
    provides = [JavaInfo],
    toolchains = [SCHEMA_JAVA_TOOLCHAIN],
    fragments = ["java"],
)
