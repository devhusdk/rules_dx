"""JVM API reference shards built from public sources by Javadoc, Dokka and Scaladoc."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//tools/docs/ir:shard.bzl", "DirectSrcsInfo", "DocsShardInfo", "direct_srcs_aspect")
load("//tools/docs/jvm:shard.bzl", "JAVA_TOOLCHAIN", "JVM_LANGUAGES", "KOTLIN_TOOLCHAIN", "jvm_shard_action")
load("//tools/docs/scala:version.bzl", "SCALA_VERSION_ATTRS", "unsupported_scala_version")

visibility(["//..."])

def _where(ctx):
    return ctx.attr._language + "_docs " + str(ctx.label)

def _shard_impl(ctx):
    language = ctx.attr._language
    lib = ctx.attr.library
    info = lib[DirectSrcsInfo]
    extension = JVM_LANGUAGES[language].extension
    own = sorted([f for f in info.srcs if f.extension == extension], key = lambda f: f.path)
    if not own:
        fail(_where(ctx) + ": library " + str(lib.label) + " lists no ." + extension + " srcs")
    if len(own) != len(info.srcs):
        fail(_where(ctx) + ": library " + str(lib.label) + " lists srcs that are not ." + extension + " files; mixed sources and srcjars are not supported")
    if info.plugins:
        fail(_where(ctx) + ": library " + str(lib.label) + " runs annotation processors or compiler plugins, which are not supported")
    if language == "scala":
        version = unsupported_scala_version(ctx)
        if version:
            fail(_where(ctx) + ": only Scala 2.13 is supported; the toolchain is " + version)
    package = ctx.attr.package or lib.label.name
    dep_shards = []
    for dep in ctx.attr.deps:
        shard_info = dep[DocsShardInfo]
        if shard_info.package == package:
            fail(_where(ctx) + ": dep " + str(dep.label) + " uses the same package '" + package + "'")
        dep_shards.append(shard_info.shard)

    action = jvm_shard_action(ctx, language, lib[JavaInfo], own, package, dep_shards, ctx.label.name, ctx.executable._adapter, ctx.executable._convert)
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(
            api_json = depset([action.api_json]),
            srcs_manifest = depset([action.manifest]),
        ),
        DocsShardInfo(language = language, package = package, shard = action.shard),
    ]

def _jvm_shard_rule(language, adapter, toolchains = [], extra_attrs = {}):
    return rule(
        doc = "Converts one " + language + " library's public API into a DocIr shard.",
        implementation = _shard_impl,
        attrs = extra_attrs | {
            "deps": attr.label_list(
                providers = [DocsShardInfo],
                doc = "Shards of libraries this one extends or links to.",
            ),
            "library": attr.label(
                mandatory = True,
                providers = [JavaInfo],
                aspects = [direct_srcs_aspect],
                doc = "The documented library; its direct srcs are documented.",
            ),
            "package": attr.string(doc = "Package segment of the symbol ids; defaults to the name of library."),
            "_adapter": attr.label(
                cfg = "exec",
                default = Label(adapter),
                executable = True,
            ),
            "_convert": attr.label(
                cfg = "exec",
                default = Label("@dx_prebuilt//dx:jvm_convert"),
                executable = True,
            ),
            "_language": attr.string(default = language),
        },
        provides = [DocsShardInfo],
        toolchains = [JAVA_TOOLCHAIN] + toolchains,
    )

java_docs = _jvm_shard_rule(
    language = "java",
    adapter = "@dx_prebuilt//:javadoc_extract",
)

kotlin_docs = _jvm_shard_rule(
    language = "kotlin",
    adapter = "@dx_prebuilt//:dokka_extract",
    toolchains = [KOTLIN_TOOLCHAIN],
)

scala_docs = _jvm_shard_rule(
    language = "scala",
    adapter = "@dx_prebuilt//:scaladoc_extract",
    extra_attrs = SCALA_VERSION_ATTRS,
)
