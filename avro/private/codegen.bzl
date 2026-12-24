"""Avro C++ and Java code generation from avro_library schemas."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/codegen:codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_srcjar")
load("//core/codegen:schema.bzl", "SCHEMA_JAVA_TOOLCHAIN", "schema_java_compile")
load("//core/quality:quality_tool.bzl", "quality_tool_executable")
load("//core/testing:providers.bzl", "display_label")
load(":providers.bzl", "AvroInfo")

visibility(["//avro"])

_COMPILER_ATTRS = {
    "_avro_union": attr.label(default = Label("@dx_prebuilt//:avro_union"), executable = True, cfg = "exec"),
}

def _union(ctx, kind, subdir):
    schemas = depset(transitive = [dep[AvroInfo].transitive_srcs for dep in ctx.attr.deps])
    if not schemas:
        fail(kind + " " + display_label(ctx.label) + ": deps own no schemas")
    union = ctx.actions.declare_file("%s/%s/%s.avsc" % (subdir, ctx.label.name, ctx.label.name))
    args = ctx.actions.args()
    args.add(union)
    args.add_all(schemas)
    ctx.actions.run(
        executable = ctx.executable._avro_union,
        inputs = schemas,
        outputs = [union],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "AvroUnion",
        toolchain = None,
        progress_message = "avro union " + str(ctx.label),
    )
    return union

def _cc_library_impl(ctx):
    pkg = ctx.label.package
    out_root = ctx.bin_dir.path + "/" + (pkg + "/" if pkg else "") + "_avro_cc/" + ctx.label.name
    union = _union(ctx, "avro_cc_library", "_avro_cc")
    header = ctx.actions.declare_file("_avro_cc/%s/%s%s.hh" % (ctx.label.name, pkg + "/" if pkg else "", ctx.label.name))
    args = ctx.actions.args()
    args.add("-i", union)
    args.add("-o", header)
    if ctx.attr.namespace:
        args.add("-n", ctx.attr.namespace)
    ctx.actions.run(
        executable = ctx.executable._avrogencpp,
        inputs = [union],
        outputs = [header],
        arguments = [args],
        execution_requirements = {"supports-path-mapping": "1"},
        mnemonic = "AvroCpp",
        toolchain = None,
        progress_message = "avrogencpp " + str(ctx.label),
    )
    runtime = ctx.attr._runtime[CcInfo]
    compilation_context = cc_common.create_compilation_context(
        headers = depset([header]),
        includes = depset([out_root]),
        quote_includes = depset([out_root]),
    )
    cc_info = cc_common.merge_cc_infos(cc_infos = [runtime, CcInfo(compilation_context = compilation_context)])
    return [
        DefaultInfo(files = depset([header])),
        cc_info,
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, "avro", "cpp", header, ctx.attr.namespace)

avro_cc_library = rule(
    implementation = _cc_library_impl,
    doc = "One C++ header with every type of the avro_library deps and their imports, and the runtime.",
    attrs = {
        "deps": attr.label_list(providers = [AvroInfo], doc = "avro_library targets to generate C++ for."),
        "namespace": attr.string(doc = "C++ namespace passed to avrogencpp."),
        "_avrogencpp": attr.label(default = Label("@dx_avro_cpp//:avrogencpp"), executable = True, cfg = "exec"),
        "_runtime": attr.label(default = Label("@dx_avro_cpp//:avro_cpp"), providers = [CcInfo]),
    } | _COMPILER_ATTRS | CODEGEN_LIBRARY_ATTRS,
    provides = [CcInfo],
)

def _java_library_impl(ctx):
    union = _union(ctx, "avro_java_library", "_avro_java")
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
