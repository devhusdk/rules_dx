"""Kotlin real quality aspects."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//java/private/quality:jvm.bzl", "RECOGNIZER", "jvm_check_hook", "jvm_classpath")
load(":kotlinc_check.bzl", "KotlincCheckInfo", "kotlinc_check_aspect")

visibility(["//core/quality/testdata", "//kotlin/tests", "//tools/testing/conformance"])

TOOLS = {
    "detekt": {
        "capabilities": ["lint"],
        "jvm_entry": "io.gitlab.arturbosch.detekt.cli.Main.main",
        "kind": "executable",
        "resources": "jvm_lint",
    },
    "kotlinc": {
        "capabilities": ["typecheck"],
        "kind": "upstream",
        "resources": "heavy",
    },
    "ktfmt": {
        "capabilities": ["format"],
        "jvm_entry": "com.facebook.ktfmt.cli.Main.main",
        "kind": "executable",
        "resources": "jvm_lint",
    },
}

SHARD_SPECS = {
    "real_kotlin_lint": {
        "extra_attrs": {
            "_detekt_jdk_classes": helper_attr(
                "jdk_classes",
                doc = "JDK classes for the classpath of detekt, which cannot resolve JDK types without them.",
            ),
            "_detekt_stdlib": helper_attr(
                "detekt_stdlib",
                doc = "The detekt jar, for the Kotlin stdlib it bundles: detekt cannot resolve the declarations of a newer stdlib.",
            ),
        },
    },
    "real_kotlin_typecheck": {
        "doc": "Additive Kotlin typecheck family aspect (delegated kotlinc over rules_kotlin targets).",
        "requires": [kotlinc_check_aspect],
    },
}

def _detekt_hook(target, ctx, _resolved, _capability, _what, _shared):
    if JavaInfo not in target:
        return real_context()
    owned = [output.compile_jar for output in target[JavaInfo].java_outputs if output.compile_jar != None]
    fallback = [helper_target(attr)[DefaultInfo].files for attr in [ctx.attr._detekt_jdk_classes, ctx.attr._detekt_stdlib]]
    return real_context(classpath = jvm_classpath(target[JavaInfo], owned, fallback = fallback))

HOOK_ORDER = ["detekt", "kotlinc"]

HOOKS = {
    "detekt": _detekt_hook,
    "kotlinc": jvm_check_hook("kotlinc", KotlincCheckInfo),
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "kotlin",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_kotlin_format_aspect = real_make_aspect(_CFG, "real_kotlin_format")

real_kotlin_lint_aspect = real_make_aspect(_CFG, "real_kotlin_lint")

real_kotlin_typecheck_aspect = real_make_aspect(_CFG, "real_kotlin_typecheck")
