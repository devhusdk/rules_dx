"""C++ and Java generation shared by the schema codegen rules of thrift, capnproto, flatbuffers and avro."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cpp_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:stage.bzl", "check_schema_imports")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_package_file", "codegen_srcjar", "codegen_tree_file")

SCHEMA_JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"

SchemaCcInfo = provider(
    doc = "C++ generated for one schema library closure.",
    fields = {
        "cc_info": "CcInfo of the generated code of the closure.",
        "generated": "List[File]: files generated for this library's own schemas.",
    },
)

SchemaJavaInfo = provider(
    doc = "Java generated and compiled for one schema library closure.",
    fields = {
        "java_info": "JavaInfo of the generated code of the closure.",
        "srcjar": "File: generated sources of this library's own schemas, or None.",
    },
)

def schema_cc_compile(ctx, name, srcs, public_hdrs, includes, quote_includes, user_compile_flags, runtime, dep_infos):
    """Compiles one library's generated C++ against the runtime and its deps' CcInfos and returns its own CcInfo."""
    cc_toolchain = find_cpp_toolchain(ctx)
    feature_configuration = cc_common.configure_features(
        ctx = ctx,
        cc_toolchain = cc_toolchain,
        requested_features = ctx.features,
        unsupported_features = ctx.disabled_features,
    )
    compilation_context, outputs = cc_common.compile(
        name = name,
        actions = ctx.actions,
        feature_configuration = feature_configuration,
        cc_toolchain = cc_toolchain,
        srcs = srcs,
        public_hdrs = public_hdrs,
        includes = includes,
        quote_includes = quote_includes,
        compilation_contexts = [runtime.compilation_context] + [d.compilation_context for d in dep_infos],
        user_compile_flags = user_compile_flags,
    )
    linking_context, _ = cc_common.create_linking_context_from_compilation_outputs(
        name = name,
        disallow_dynamic_library = True,
        actions = ctx.actions,
        feature_configuration = feature_configuration,
        cc_toolchain = cc_toolchain,
        compilation_outputs = outputs,
        linking_contexts = [runtime.linking_context] + [d.linking_context for d in dep_infos],
    )
    return CcInfo(compilation_context = compilation_context, linking_context = linking_context)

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

def schema_java_aspect_outputs(ctx, target, info, aspect_info, subdir, generator, java_args, mnemonic, progress_message, tools = None):
    """Returns the JavaInfo of one schema library's closure and its srcjar, None for a library without schemas."""
    dep_infos = [dep[aspect_info].java_info for dep in ctx.rule.attr.deps]
    runtime = ctx.attr._runtime[JavaInfo]
    if not info.direct_srcs:
        return java_common.merge(dep_infos + [runtime]), None
    name = target.label.name
    tree = ctx.actions.declare_directory(subdir + "/" + name + "_src")
    ctx.actions.run(
        executable = generator,
        toolchain = None,
        tools = tools or [],
        inputs = info.staged,
        outputs = [tree],
        arguments = [java_args(ctx, info, tree)],
        mnemonic = mnemonic,
        progress_message = progress_message + " " + str(target.label),
    )
    srcjar = codegen_srcjar(ctx, [tree], subdir + "/" + name + ".srcjar", mnemonic + "Srcjar")
    return schema_java_compile(ctx, srcjar, subdir + "/" + name + ".jar", dep_infos + [runtime]), srcjar

def schema_java_library_providers(ctx, schema_kind, aspect_info):
    """Providers of a <schema>_java_library: its deps' srcjars, their JavaInfo with the runtime, and the codegen plan."""
    aspect_infos = [dep[aspect_info] for dep in ctx.attr.deps]
    srcjars = [info.srcjar for info in aspect_infos if info.srcjar]
    return [
        DefaultInfo(files = depset(srcjars)),
        java_common.merge([info.java_info for info in aspect_infos] + [ctx.attr._runtime[JavaInfo]]),
        dx_quality_sources([], [], str(ctx.label)),
    ] + codegen_library_providers(ctx, schema_kind, "java", [codegen_package_file(f) for f in srcjars])

def schema_cc_aspect(info, generate, attrs, runtime = None, copts = []):
    """Aspect generating each schema library's C++ once; generate(ctx, target, schemas) returns struct(srcs, hdrs, includes, quote_includes). Without a runtime the C++ is headers only and is not compiled."""

    def _impl(target, ctx):
        schemas = target[info]
        dep_infos = [dep[SchemaCcInfo].cc_info for dep in ctx.rule.attr.deps]
        if not schemas.direct_srcs:
            return [SchemaCcInfo(cc_info = cc_common.merge_cc_infos(cc_infos = dep_infos), generated = [])]
        out = generate(ctx, target, schemas)
        if runtime:
            own = schema_cc_compile(
                ctx,
                name = target.label.name + "_schema_cc",
                srcs = out.srcs,
                public_hdrs = out.hdrs,
                includes = out.includes,
                quote_includes = out.quote_includes,
                user_compile_flags = copts,
                runtime = ctx.attr._runtime[CcInfo],
                dep_infos = dep_infos,
            )
        else:
            own = CcInfo(compilation_context = cc_common.create_compilation_context(
                headers = depset(out.hdrs),
                includes = depset(out.includes),
                quote_includes = depset(out.quote_includes),
            ))
        return [SchemaCcInfo(
            cc_info = cc_common.merge_cc_infos(cc_infos = [own] + dep_infos),
            generated = depset(out.hdrs + out.srcs).to_list(),
        )]

    compile_attrs = {"_runtime": attr.label(default = runtime, providers = [CcInfo])} | CC_TOOLCHAIN_ATTRS if runtime else {}
    return aspect(
        implementation = _impl,
        attr_aspects = ["deps"],
        attrs = attrs | compile_attrs,
        required_providers = [info],
        provides = [SchemaCcInfo],
        fragments = ["cpp"] if runtime else [],
        toolchains = use_cc_toolchain() if runtime else [],
    )

def schema_cc_library(kind, info, cc_aspect, runtime, doc, attrs = {}):
    """Rule merging the C++ that cc_aspect generated for its deps with the runtime."""

    def _impl(ctx):
        check_schema_imports(ctx, kind, [dep[info] for dep in ctx.attr.deps])
        aspect_infos = [dep[SchemaCcInfo] for dep in ctx.attr.deps]
        generated = [f for aspect_info in aspect_infos for f in aspect_info.generated]
        return [
            DefaultInfo(files = depset(generated)),
            cc_common.merge_cc_infos(
                cc_infos = [ctx.attr._runtime[CcInfo]] + [aspect_info.cc_info for aspect_info in aspect_infos],
            ),
            dx_quality_sources([], [], str(ctx.label)),
        ] + codegen_library_providers(ctx, kind, "cpp", [codegen_tree_file(f) for f in generated])

    return rule(
        implementation = _impl,
        doc = doc,
        attrs = {
            "deps": attr.label_list(providers = [info], aspects = [cc_aspect], doc = "Schema libraries to generate C++ for."),
            "_runtime": attr.label(default = runtime, providers = [CcInfo]),
        } | attrs | CODEGEN_LIBRARY_ATTRS,
        provides = [CcInfo],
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
