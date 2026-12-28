"""Java generation shared by the schema codegen rules of thrift, capnproto, flatbuffers and avro."""

load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_package_file", "codegen_srcjar")

visibility(["//avro/private", "//capnproto/private", "//flatbuffers/private", "//thrift/private", "//tools/testing"])

SCHEMA_JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"

SchemaJavaInfo = provider(
    doc = "Java generated and compiled for one schema library closure.",
    fields = {
        "java_info": "JavaInfo of the generated code of the closure.",
        "srcjar": "File: generated sources of this library's own schemas, or None.",
    },
)

def schema_java_compile(ctx, srcjar, jar_name, deps):
    """Compiles one generated srcjar against deps into the declared jar_name and returns its JavaInfo."""
    return java_common.compile(
        ctx,
        source_jars = [srcjar],
        deps = deps,
        output = ctx.actions.declare_file(jar_name),
        java_toolchain = ctx.toolchains[SCHEMA_JAVA_TOOLCHAIN].java,
        javac_opts = ["-Xlint:none", "-nowarn"],
    )

def schema_java_aspect(info, generate, attrs, runtime, subdir, mnemonic):
    """Aspect generating and compiling each schema library's Java once; generate(ctx, target, schemas, path) returns the source trees it declared at or below path."""

    def _impl(target, ctx):
        schemas = target[info]
        deps = [dep[SchemaJavaInfo].java_info for dep in ctx.rule.attr.deps] + [ctx.attr._runtime[JavaInfo]]
        if not schemas.direct_srcs:
            return [SchemaJavaInfo(java_info = java_common.merge(deps), srcjar = None)]
        base = subdir + "/" + target.label.name
        srcjar = codegen_srcjar(ctx, generate(ctx, target, schemas, base + "_src"), base + ".srcjar", mnemonic + "Srcjar")
        return [SchemaJavaInfo(java_info = schema_java_compile(ctx, srcjar, base + ".jar", deps), srcjar = srcjar)]

    return aspect(
        implementation = _impl,
        attr_aspects = ["deps"],
        attrs = attrs | {
            "_runtime": attr.label(default = runtime, providers = [JavaInfo]),
            "_zipper": attr.label(default = Label("@bazel_tools//tools/zip:zipper"), executable = True, cfg = "exec"),
        },
        required_providers = [info],
        provides = [SchemaJavaInfo],
        toolchains = [SCHEMA_JAVA_TOOLCHAIN],
        fragments = ["java"],
    )

def schema_java_library(kind, info, java_aspect, runtime, doc):
    """Rule merging the Java that java_aspect generated for its deps with the runtime."""

    def _impl(ctx):
        check_schema_imports(ctx, kind, [dep[info] for dep in ctx.attr.deps])
        aspect_infos = [dep[SchemaJavaInfo] for dep in ctx.attr.deps]
        srcjars = [aspect_info.srcjar for aspect_info in aspect_infos if aspect_info.srcjar]
        return [
            DefaultInfo(files = depset(srcjars)),
            java_common.merge([aspect_info.java_info for aspect_info in aspect_infos] + [ctx.attr._runtime[JavaInfo]]),
            dx_quality_sources([], [], str(ctx.label)),
        ] + codegen_library_providers(ctx, kind, "java", [codegen_package_file(f) for f in srcjars])

    return rule(
        implementation = _impl,
        doc = doc,
        attrs = {
            "deps": attr.label_list(providers = [info], aspects = [java_aspect], doc = "Schema libraries to generate Java for."),
            "_runtime": attr.label(default = runtime, providers = [JavaInfo]),
        } | CODEGEN_LIBRARY_ATTRS,
        provides = [JavaInfo],
    )
