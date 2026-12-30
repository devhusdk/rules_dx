"""JVM real quality aspects."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:platform_key.bzl", "target_is_os")
load("//core/quality:family_hooks.bzl", "LISTED_ONLY", "stage", "without")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_classpath", "real_config", "real_context", "real_make_aspect", "real_member")
load("//java/private/quality:jvm_check.bzl", "JavacCheckInfo", "jvm_check_aspect", "jvm_check_skip_aspect")

visibility(["//core/quality", "//core/quality/testdata", "//java/tests", "//kotlin/private/quality", "//kotlin/tests", "//scala/private/quality", "//scala/tests", "//tools/testing/conformance"])

TOOLS = {
    "google_java_format": {
        "capabilities": ["format"],
        "jvm_entry": "com.google.googlejavaformat.java.Main.main",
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
        "jvm_entry": "net.sourceforge.pmd.cli.PmdCli.mainWithoutExit",
        "kind": "executable",
        "resources": "jvm_lint",
    },
    "spotbugs": {
        "capabilities": ["lint"],
        "jvm_entry": "edu.umd.cs.findbugs.LaunchAppropriateUI.main",
        "kind": "executable",
        "resources": "jvm_lint",
        "shard": "bytecode",
    },
}

# Why: an attribute that detects Android targets, not a limit.
SHARD_SPECS = {
    "real_bytecode_lint": {
        "extra_attrs": {
            "_android_os": attr.label(
                default = "@platforms//os:android",
                doc = "Marks the targets whose android.jar replaces the JDK classes.",
            ),
            "_jdk_classes": helper_attr(
                "jdk_classes",
                doc = "JDK classes for Android targets: SpotBugs skips those of its own JVM once android.jar supplies java.lang.Object, but its detectors look up classes that Android lacks.",
            ),
        },
    },
    "real_jvm_typecheck": {
        "requires": [jvm_check_skip_aspect, jvm_check_aspect],
    },
}

def jvm_classpath(java_info, owned, fallback = []):
    """The real_classpath of a target's owned jars, with the runtime and compile classpaths as depsets that the runner, not analysis, flattens."""
    runtime = [java_info.transitive_runtime_jars]
    compile = [java_info.transitive_compile_time_jars]
    if java_info.compilation_info != None:
        runtime.append(java_info.compilation_info.runtime_classpath)
        compile.append(java_info.compilation_info.compilation_classpath)
    return real_classpath(owned = owned, runtime = runtime, compile = compile, fallback = fallback)

_CLASSLESS = ["module-info.java", "package-info.java"]

def _spotbugs_hook(target, ctx, resolved, _capability, _what, _shared):
    if JavaInfo not in target:
        return without(resolved, "spotbugs", LISTED_ONLY)
    paths = [path for planned in resolved if planned["tool"] == "spotbugs" for path in planned["sources"]]
    if all([path.split("/")[-1] in _CLASSLESS for path in paths]):
        return without(resolved, "spotbugs", "the target declares no class to check")
    owned = {}
    for output in target[JavaInfo].java_outputs:
        if output.class_jar != None and ".." not in output.class_jar.short_path.split("/"):
            owned[output.class_jar.path] = output.class_jar
    if len(owned) == 0:
        return without(resolved, "spotbugs", LISTED_ONLY)
    owned = sorted(owned.values(), key = lambda f: f.short_path)
    fallback = [helper_target(ctx.attr._jdk_classes)[DefaultInfo].files] if target_is_os(ctx, "_android_os") else []
    tool_files = []
    inputs = []
    for jar in owned:
        stage(tool_files, inputs, "dx-spotbugs/owned/" + jar.short_path, jar)
    return real_context(tool_files = tool_files, inputs = inputs, classpath = jvm_classpath(target[JavaInfo], owned, fallback), options = {"args": ["max"]})

def jvm_check_hook(tool, check_info):
    """Returns the context hook that hands the log in a tool's check_info to the runner."""

    def _hook(target, _ctx, resolved, _capability, _what, _shared):
        if check_info not in target:
            return without(resolved, tool, LISTED_ONLY)
        info = target[check_info]
        if info.skipped:
            return without(resolved, tool, info.skipped)
        files = [info.log] + info.unused_deps
        return real_context(upstream = files, late_inputs = files)

    return _hook

HOOK_ORDER = ["spotbugs", "javac"]

HOOKS = {
    "spotbugs": _spotbugs_hook,
    "javac": jvm_check_hook("javac", JavacCheckInfo),
}

_JVM_SOURCE_KINDS = ["java_library", "kt_jvm_library"]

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

real_bytecode_lint_aspect = real_make_aspect(_CFG, "real_bytecode_lint")

real_jvm_typecheck_aspect = real_make_aspect(_CFG, "real_jvm_typecheck")
