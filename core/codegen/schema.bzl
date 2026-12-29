"""C++ generation shared by the schema codegen rules of thrift, capnproto, flatbuffers and avro."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "CC_TOOLCHAIN_ATTRS", "find_cpp_toolchain", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//core:stage.bzl", "check_schema_imports", "check_schema_outputs")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":codegen.bzl", "CODEGEN_LIBRARY_ATTRS", "codegen_library_file", "codegen_library_providers", "codegen_tree_file")

visibility(["//avro/private", "//capnproto/private", "//flatbuffers/private", "//thrift/private", "//tools/testing"])

SchemaCcInfo = provider(
    doc = "C++ generated for one schema library closure.",
    fields = {
        "cc_info": "CcInfo of the generated code of the closure.",
        "generated": "List[File]: files generated for this library's own schemas.",
        "imports": "depset[struct]: what the generator of a library needs to import each library of the closure, dependencies first.",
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

def schema_cc_aspect(info, generate, attrs, runtime = None, copts = []):
    """Aspect generating each schema library's C++ once; generate(ctx, target, schemas) returns struct(srcs, hdrs, includes, quote_includes) and, for a generator that reads them from the SchemaCcInfo of the deps, a list of imports. Without a runtime the C++ is headers only and is not compiled; with one, it is compiled as the C++ standard of the toolchain or of --cxxopt, like a cc_library."""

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

def schema_cc_library(kind, info, cc_aspect, runtime, doc, attrs = {}, header = None, staged = True, plan_prefix = None):
    """Rule merging the C++ that cc_aspect generated for its deps with the runtime; staged tells whether info has the import paths of stage_schemas; header(import path) names the header of a schema when the generated code includes it without its directory; plan_prefix(ctx.attr) goes before the include path in the dx sync projection of a variant that generates other content at the same include paths."""

    def _impl(ctx):
        schemas = [dep[info] for dep in ctx.attr.deps]
        if staged:
            check_schema_imports(ctx, kind, schemas)
        if header:
            check_schema_outputs(ctx, kind, schemas, header)
        aspect_infos = [dep[SchemaCcInfo] for dep in ctx.attr.deps]
        generated = [f for aspect_info in aspect_infos for f in aspect_info.generated]
        prefix = plan_prefix(ctx.attr) if plan_prefix else ""
        plan_files = {f.path: codegen_library_file(f.file, prefix + f.path) for f in [codegen_tree_file(g) for g in generated]}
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
