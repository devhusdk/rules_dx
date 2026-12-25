"""C++ and Java generation shared by the schema codegen rules of thrift, capnproto, flatbuffers and avro."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cpp_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:cc_driver.bzl", "cxx_standard_flag")
load("//core:stage.bzl", "check_schema_imports", "check_schema_outputs")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_providers", "codegen_package_file", "codegen_srcjar", "codegen_tree_file")

visibility(["//avro/private", "//capnproto/private", "//flatbuffers/private", "//thrift/private", "//tools/testing"])

SCHEMA_JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"

SchemaCcInfo = provider(
    doc = "C++ generated for one schema library closure.",
    fields = {
        "cc_info": "CcInfo of the generated code of the closure.",
        "generated": "List[File]: files generated for this library's own schemas.",
        "imports": "depset[struct]: what the generator of a library needs to import each library of the closure, dependencies first.",
    },
)

SchemaJavaInfo = provider(
    doc = "Java generated and compiled for one schema library closure.",
    fields = {
        "java_info": "JavaInfo of the generated code of the closure.",
        "srcjar": "File: generated sources of this library's own schemas, or None.",
    },
)

def schema_cc_compile(ctx, name, srcs, public_hdrs, includes, quote_includes, cxx_standard, copts, runtime, dep_infos):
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
        user_compile_flags = [cxx_standard_flag(cc_toolchain, cxx_standard)] + copts,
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

def schema_cc_aspect(info, generate, attrs, runtime = None, cxx_standard = None, copts = []):
    """Aspect generating each schema library's C++ once; generate(ctx, target, schemas) returns struct(srcs, hdrs, includes, quote_includes) and, for a generator that reads them from the SchemaCcInfo of the deps, a list of imports. Without a runtime the C++ is headers only and is not compiled; with one, it is compiled as cxx_standard, such as c++17."""
    if runtime and not cxx_standard:
        fail("schema_cc_aspect: runtime %s needs a cxx_standard, such as c++17" % runtime)

    def _impl(target, ctx):
        schemas = target[info]
        dep_infos = [dep[SchemaCcInfo].cc_info for dep in ctx.rule.attr.deps]
        dep_imports = [dep[SchemaCcInfo].imports for dep in ctx.rule.attr.deps]
        if not schemas.direct_srcs:
            return [SchemaCcInfo(cc_info = cc_common.merge_cc_infos(cc_infos = dep_infos), generated = [], imports = depset(order = "postorder", transitive = dep_imports))]
        out = generate(ctx, target, schemas)
        if runtime:
            own = schema_cc_compile(
                ctx,
                name = target.label.name + "_schema_cc",
                srcs = out.srcs,
                public_hdrs = out.hdrs,
                includes = out.includes,
                quote_includes = out.quote_includes,
                cxx_standard = cxx_standard,
                copts = copts,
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
            imports = depset(getattr(out, "imports", []), order = "postorder", transitive = dep_imports),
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

def schema_cc_library(kind, info, cc_aspect, runtime, doc, attrs = {}, header = None, staged = True):
    """Rule merging the C++ that cc_aspect generated for its deps with the runtime; staged tells whether info has the import paths of stage_schemas; header(import path) names the header of a schema when the generated code includes it without its directory."""

    def _impl(ctx):
        schemas = [dep[info] for dep in ctx.attr.deps]
        if staged:
            check_schema_imports(ctx, kind, schemas)
        if header:
            check_schema_outputs(ctx, kind, schemas, header)
        aspect_infos = [dep[SchemaCcInfo] for dep in ctx.attr.deps]
        generated = [f for aspect_info in aspect_infos for f in aspect_info.generated]
        plan_files = {f.path: f for f in [codegen_tree_file(g) for g in generated]}
        return [
            DefaultInfo(files = depset(generated)),
            cc_common.merge_cc_infos(
                cc_infos = [ctx.attr._runtime[CcInfo]] + [aspect_info.cc_info for aspect_info in aspect_infos],
            ),
            dx_quality_sources([], [], str(ctx.label)),
        ] + codegen_library_providers(ctx, kind, "cpp", plan_files.values())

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
