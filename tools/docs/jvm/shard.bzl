"""The JVM API reference shard action of the JVM docs aspects."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "file_path")
load("//core/quality:quality_tool.bzl", "helper_target")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_option", "docs_package", "docs_shard_groups", "extract_shard_action", "srcs_manifest")

visibility(["//tools/docs/kotlin", "//tools/docs/scala"])

JAVA_TOOLCHAIN = "@bazel_tools//tools/jdk:toolchain_type"
KOTLIN_TOOLCHAIN = "@rules_kotlin//kotlin/internal:kt_toolchain_type"

JVM_LANGUAGES = {
    "java": struct(extension = "java", mnemonic = "DxDocsJavadoc"),
    "kotlin": struct(extension = "kt", mnemonic = "DxDocsDokka"),
    "scala": struct(extension = "scala", mnemonic = "DxDocsScaladoc"),
}

JVM_DOCS_ATTRS = DOCS_ATTRS | {
    "docs_deps": attr.label_list(doc = "Libraries whose API reference this one extends or links to. For a library in another JVM language, name its <name>.docs target."),
}

JVM_DOCS_ATTR_ASPECTS = ["docs_deps"]

def _jvm_shard_action(ctx, language, java_info, own, package, dep_shards, stem, adapter_tool, convert_tool):
    """Runs the language adapter and the DocIr converter for one JVM library."""
    own_jars = []
    compiled = []
    for output in java_info.java_outputs:
        if output.compile_jar:
            own_jars.append(output.compile_jar.path)
            compiled.append(output.compile_jar)
        if output.class_jar:
            own_jars.append(output.class_jar.path)

    jar_sets = [java_info.transitive_compile_time_jars]
    if language == "kotlin":
        jar_sets.append(ctx.toolchains[KOTLIN_TOOLCHAIN].jvm_stdlibs.transitive_compile_time_jars)
    classpath = depset(transitive = jar_sets)

    manifest = srcs_manifest(ctx, stem, own)
    classpath_file = ctx.actions.declare_file(stem + ".classpath.txt")
    classpath_lines = ctx.actions.args()
    classpath_lines.set_param_file_format("multiline")
    classpath_lines.add_all(classpath, map_each = file_path, uniquify = True)
    ctx.actions.write(classpath_file, classpath_lines)
    own_jars_file = ctx.actions.declare_file(stem + ".own_jars.txt")
    ctx.actions.write(own_jars_file, "".join([path + "\n" for path in sorted(own_jars)]))

    api_json = ctx.actions.declare_file(stem + ".api.json")
    release = ctx.toolchains[JAVA_TOOLCHAIN].java.source_version
    adapter = ctx.actions.args()
    adapter.add("--srcs-manifest", manifest)
    adapter.add("--classpath-file", classpath_file)
    adapter.add("--own-jars-file", own_jars_file)
    adapter.add("--release", release)
    adapter.add("--out", api_json)
    ctx.actions.run(
        executable = adapter_tool,
        arguments = [adapter],
        inputs = depset(own + compiled + [manifest, classpath_file, own_jars_file], transitive = [classpath]),
        outputs = [api_json],
        mnemonic = JVM_LANGUAGES[language].mnemonic,
        toolchain = None,
        resource_set = dx_heavy_resources,
        progress_message = "Reading " + language + " API docs for %{label}",
        use_default_shell_env = False,
    )

    flags = [
        ("--json", api_json),
        ("--language", language),
        ("--package", package),
        ("--srcs-manifest", manifest),
    ] + [("--dep-shard", dep_shard) for dep_shard in dep_shards]
    shard = extract_shard_action(ctx, convert_tool, stem, "jvm_convert", language, flags, [api_json, manifest] + dep_shards)
    return struct(api_json = api_json, manifest = manifest, shard = shard)

def _dep_shards(ctx, package):
    shards = []
    for dep in docs_option(ctx, "deps", []):
        if DocsShardInfo not in dep:
            fail("docs_deps of {}: {} has no API reference; name a library in the same language or a <name>.docs target".format(ctx.label, dep.label))
        info = dep[DocsShardInfo]
        if info.package == package:
            fail("docs_deps of {}: {} uses the same package '{}'; set docs_package on one of them".format(ctx.label, dep.label, package))
        shards.append(info.shard)
    return shards

def jvm_docs_aspect_result(target, ctx, language):
    """Returns the docs aspect output groups for a library written only in `language`."""
    if JavaInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary") or ctx.label.name.endswith("_upstream"):
        return []
    srcs = sorted(getattr(ctx.rule.files, "srcs", []), key = lambda f: f.path)
    if not srcs or getattr(ctx.rule.attr, "plugins", []):
        return []
    extension = JVM_LANGUAGES[language].extension
    if not all([f.extension == extension for f in srcs]):
        return []
    if ctx.toolchains[JAVA_TOOLCHAIN] == None:
        return []
    adapter = helper_target(getattr(ctx.attr, "_" + language + "_extract")).files_to_run
    package = docs_package(ctx)
    action = _jvm_shard_action(ctx, language, target[JavaInfo], srcs, package, _dep_shards(ctx, package), "_dx_docs/" + ctx.label.name, adapter, helper_target(ctx.attr._jvm_convert).files_to_run)
    return docs_shard_groups(ctx, action.shard, {"api_json": depset([action.api_json]), "srcs_manifest": depset([action.manifest])})
