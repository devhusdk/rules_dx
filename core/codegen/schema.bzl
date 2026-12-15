"""C++ and Java generation shared by the schema codegen rules of thrift, capnproto, flatbuffers and avro."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "find_cpp_toolchain")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:wrapper.bzl", "dx_quality_sources")
load(":codegen.bzl", "codegen_library_providers", "codegen_package_file", "codegen_srcjar")

SCHEMA_JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"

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
    """Generates, packs and compiles the Java of one schema library for its per-library aspect.

    A library without schemas only groups its deps, so it runs neither the
    generator nor javac and its srcjar is None.

    Args:
      ctx: the aspect context; ctx.attr._runtime is the JavaInfo runtime, ctx.attr._zipper the zipper.
      target: the schema library the aspect visits.
      info: the schema provider of target, with direct_srcs and staged.
      aspect_info: the aspect's provider, read from each dep for its java_info.
      subdir: package-relative directory of the tree, srcjar and jar.
      generator: executable that writes the Java sources.
      java_args: function (ctx, info, tree) returning the generator Args that write
        the Java of info's own schemas into the tree artifact.
      mnemonic: generator action mnemonic; the srcjar action appends Srcjar.
      progress_message: generator progress prefix; the target label follows it.
      tools: extra tools of the generator action.

    Returns:
      (JavaInfo of the closure, srcjar File or None).
    """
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
    srcjar = codegen_srcjar(ctx, tree, subdir + "/" + name + ".srcjar", mnemonic + "Srcjar")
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
