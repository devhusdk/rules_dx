"""JVM real quality aspects."""

load("@rules_java//java/common:java_common.bzl", "java_common")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:platform_key.bzl", "target_is_os")
load("//core/quality:family_hooks.bzl", "default_files_hook", "stage", "without")
load("//core/quality:quality_tool.bzl", "quality_tool_binary")
load("//core/quality:real_core.bzl", "real_classpath", "real_config", "real_config_flag", "real_context", "real_jvm_entry", "real_make_aspect", "real_member")
load("//java/private/quality:jvm_check.bzl", "JvmCheckInfo", "jvm_check_aspect")
load("//java/private/quality:jvm_info.bzl", "JvmAndroidSdkInfo", "android_sdk_jars")
load("//java/private/quality/tools:jar_lsp_tool.bzl", "PklLspToolInfo")

visibility(["//core/quality/testdata", "//java/tests", "//kotlin/private/quality", "//scala/private/quality", "//tools/testing/conformance", "@dx_quality//..."])

def _runtime_classpath(tool):
    return tool[java_common.JavaRuntimeClasspathInfo].runtime_classpath

TOOLS = {
    "google_java_format": {
        "capabilities": ["format"],
        "kind": "executable",
        "resources": "jvm_lint",
    },
    "javac": {
        "capabilities": ["typecheck"],
        "kind": "upstream",
        "resources": "heavy",
    },
    "pmd": {
        "capabilities": ["lint"],
        "config": real_config_flag("//config:config_pmd"),
        "jvm_entry": real_jvm_entry("net.sourceforge.pmd.cli.PmdCli.mainWithoutExit", _runtime_classpath),
        "kind": "executable",
        "resources": "jvm_lint",
    },
    "pkl_lsp": {
        "extra": "runfiles",
        "kind": "executable",
        "resources": "jvm_lint",
        "shard": "pkl",
    },
    "spotbugs": {
        "config": real_config_flag("//config:config_spotbugs"),
        "capabilities": ["lint"],
        "jvm_entry": real_jvm_entry("edu.umd.cs.findbugs.LaunchAppropriateUI.main", _runtime_classpath),
        "kind": "executable",
        "resources": "jvm_lint",
    },
}

SHARD_SPECS = {
    "real_jvm_format": {
        "capability": "format",
        "doc": "Additive JVM format family aspect (google-java-format).",
    },
    "real_jvm_lint": {
        "capability": "lint",
        "doc": "Additive JVM lint family aspect (PMD, SpotBugs).",
        "extra_attrs": {
            "_android_os": attr.label(
                default = "@platforms//os:android",
                doc = "Marks the targets whose android.jar replaces the JDK classes.",
            ),
            "_jdk_classes": attr.label(
                cfg = "exec",
                default = "@rules_java//toolchains:platformclasspath",
                doc = "JDK classes for Android targets: SpotBugs skips those of its own JVM once android.jar supplies java.lang.Object, but its detectors look up classes that Android lacks.",
            ),
            "_jacoco_runtime": attr.label(
                default = "@bazel_tools//tools/jdk:JacocoCoverage",
                providers = [JavaInfo],
                doc = "JaCoCo runtime SpotBugs needs to resolve coverage-instrumented classes.",
            ),
        },
        "required_aspect_providers": [[JvmAndroidSdkInfo]],
    },
    "real_jvm_typecheck": {
        "capability": "typecheck",
        "doc": "Additive JVM typecheck family aspect (javac).",
        "requires": [jvm_check_aspect],
    },
    "real_pkl_lint": {
        "capability": "lint",
        "doc": "Additive Pkl lint family aspect (pkl-lsp).",
        "shard": "pkl",
    },
}

def jvm_classpath(java_info, owned, extra = [], fallback = []):
    """The real_classpath of a target's owned jars, with the runtime and compile classpaths as depsets that the runner, not analysis, flattens."""
    runtime = [java_info.transitive_runtime_jars]
    compile = [java_info.transitive_compile_time_jars]
    if java_info.compilation_info != None:
        runtime.append(java_info.compilation_info.runtime_classpath)
        compile.append(java_info.compilation_info.compilation_classpath)
    return real_classpath(owned = owned, runtime = runtime, compile = compile, extra = extra, fallback = fallback)

def _spotbugs_hook(target, ctx, resolved, _capability, _what, _shared):
    if JavaInfo not in target:
        return without(resolved, "spotbugs")
    owned = {}
    for output in target[JavaInfo].java_outputs:
        if output.class_jar != None and ".." not in output.class_jar.short_path.split("/"):
            owned[output.class_jar.path] = output.class_jar
    if len(owned) == 0:
        return without(resolved, "spotbugs")
    owned = sorted(owned.values(), key = lambda f: f.short_path)
    android_jars = android_sdk_jars(target)
    extra = [android_jars]
    fallback = []
    if android_jars or target_is_os(ctx, "_android_os"):
        fallback.append(ctx.attr._jdk_classes[DefaultInfo].files)
    if ctx.configuration.coverage_enabled and hasattr(ctx.attr, "_jacoco_runtime"):
        classes_that_instrumented_code_calls = ctx.attr._jacoco_runtime[JavaInfo].transitive_runtime_jars
        extra.append(classes_that_instrumented_code_calls)
    tool_files = []
    inputs = []
    for jar in owned:
        stage(tool_files, inputs, "dx-spotbugs/owned/" + jar.short_path, jar)
    return real_context(tool_files = tool_files, inputs = inputs, classpath = jvm_classpath(target[JavaInfo], owned, extra, fallback), options = {"args": ["max"]})

def jvm_check_hook(tool):
    """Returns the context hook that hands one JvmCheckInfo tool's log to the runner."""

    def _hook(target, _ctx, resolved, _capability, _what, _shared):
        if JvmCheckInfo not in target or target[JvmCheckInfo].tool != tool:
            return without(resolved, tool)
        files = [target[JvmCheckInfo].log] + target[JvmCheckInfo].unused_deps
        return real_context(upstream = files, late_inputs = files)

    return _hook

_PKL_FILES_HOOK = default_files_hook(["pkl"])

def _pkl_lsp_hook(target, ctx, resolved, capability, what, shared):
    context = _PKL_FILES_HOOK(target, ctx, resolved, capability, what, shared)
    bundle = quality_tool_binary(ctx.attr._pkl_lsp, "pkl_lsp")[PklLspToolInfo]
    return real_context(
        resolve_lists = context.resolve_lists,
        options = {"path_tools": [("java", bundle.java), ("pkl-lsp.jar", bundle.jar), ("pkl-lsp-natives.jar", bundle.natives)]},
    )

HOOK_ORDER = ["spotbugs", "javac", "pkl_lsp"]

HOOKS = {
    "spotbugs": _spotbugs_hook,
    "javac": jvm_check_hook("javac"),
    "pkl_lsp": _pkl_lsp_hook,
}

_JVM_SOURCE_KINDS = ["android_library", "java_library", "kt_android_library", "kt_jvm_library"]

def _jvm_sources(target, ctx):
    if JavaInfo not in target or ctx.rule.kind not in _JVM_SOURCE_KINDS:
        return None
    srcs = getattr(ctx.rule.files, "srcs", None)
    if srcs == None:
        return struct(files = [], error = "upstream " + ctx.rule.kind + " target has no readable srcs; unsupported ownership is unchecked, not clean")
    return struct(files = list(srcs), error = "")

RECOGNIZER = _jvm_sources

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "jvm",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_jvm_format_aspect = real_make_aspect(_CFG, "real_jvm_format")

real_jvm_lint_aspect = real_make_aspect(_CFG, "real_jvm_lint")

real_jvm_typecheck_aspect = real_make_aspect(_CFG, "real_jvm_typecheck")

real_pkl_lint_aspect = real_make_aspect(_CFG, "real_pkl_lint")
