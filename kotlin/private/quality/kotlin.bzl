"""Kotlin real quality aspects."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_kotlin//kotlin/internal:opts.bzl", "KotlincOptions")
load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//java/private/quality:jvm.bzl", "RECOGNIZER", "jvm_aux_jars", "jvm_check_hook", "jvm_owned_jars")
load("//java/private/quality:jvm_info.bzl", "JvmAndroidSdkInfo", "android_sdk_jars")
load(":kotlinc_check.bzl", "kotlinc_check_aspect")

_KT_TOOLCHAIN_TYPE = "@rules_kotlin//kotlin/internal:kt_toolchain_type"

TOOLS = {
    "detekt": {
        "attr": attr.label(default = "//config:tool_detekt", cfg = "exec", executable = True),
        "capabilities": ["lint"],
        "engine": "split",
        "kind": "executable",
        "resources": "heavy",
        "shard": "kotlin",
    },
    "kotlinc": {
        "capabilities": ["typecheck"],
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "kotlin",
        "split_typecheck": True,
    },
    "ktfmt": {
        "attr": attr.label(default = "//config:tool_ktfmt", cfg = "exec", executable = True),
        "capabilities": ["format"],
        "engine": "split",
        "kind": "executable",
        "resources": "heavy",
        "shard": "kotlin",
    },
}

SHARD_SPECS = {
    "real_kotlin_format": {
        "capability": "format",
        "doc": "Additive Kotlin format family aspect (ktfmt).",
        "shard": "kotlin",
    },
    "real_kotlin_lint": {
        "capability": "lint",
        "doc": "Additive Kotlin lint family aspect (detekt with the target's compile classpath for type resolution).",
        "required_aspect_providers": [[JvmAndroidSdkInfo]],
        "shard": "kotlin",
        "toolchains": [config_common.toolchain_type(_KT_TOOLCHAIN_TYPE, mandatory = False)],
    },
    "real_kotlin_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Kotlin typecheck family aspect (delegated kotlinc over rules_kotlin targets).",
        "requires": [kotlinc_check_aspect],
        "shard": "kotlin",
    },
}

def _jvm_target(ctx):
    toolchain = ctx.toolchains[_KT_TOOLCHAIN_TYPE]
    attrs = ctx.rule.attr
    opts = attrs.kotlinc_opts[KotlincOptions] if getattr(attrs, "kotlinc_opts", None) else (toolchain.kotlinc_options if toolchain else None)
    return getattr(opts, "jvm_target", None) or (toolchain.jvm_target if toolchain else None)

def _detekt_hook(target, ctx, _resolved, capability, _what, _shared):
    if capability != "lint" or JavaInfo not in target:
        return real_context()
    owned = jvm_owned_jars(target[JavaInfo])
    classpath = jvm_aux_jars(target[JavaInfo], owned)
    for jar in android_sdk_jars(target).to_list():
        classpath[jar.path] = jar
    tool_files = []
    inputs = []
    for index, jar in enumerate(sorted(classpath.values(), key = lambda f: f.short_path)):
        stage(tool_files, inputs, "dx-detekt/classpath/%d-%s" % (index, jar.basename), jar)
    jvm_target = _jvm_target(ctx)
    return real_context(tool_files = tool_files, inputs = inputs, options = {"args": [jvm_target]} if jvm_target else {})

HOOK_ORDER = ["detekt", "kotlinc"]

HOOKS = {
    "detekt": _detekt_hook,
    "kotlinc": jvm_check_hook("kotlinc"),
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_kotlin_format_aspect = real_make_aspect(_CFG, "real_kotlin_format")

real_kotlin_lint_aspect = real_make_aspect(_CFG, "real_kotlin_lint")

real_kotlin_typecheck_aspect = real_make_aspect(_CFG, "real_kotlin_typecheck")
