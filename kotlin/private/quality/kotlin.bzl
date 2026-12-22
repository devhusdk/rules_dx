"""Kotlin real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")
load("//java/private/quality:jvm.bzl", "RECOGNIZER", "jvm_check_hook")
load(":kotlinc_check.bzl", "kotlinc_check_aspect")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "detekt": {
        "capabilities": ["lint"],
        "config": real_config_flag("//config:config_detekt"),
        "jvm_entry": "io.gitlab.arturbosch.detekt.cli.Main.main",
        "kind": "executable",
        "resources": "jvm_lint",
        "shard": "kotlin",
    },
    "kotlinc": {
        "capabilities": ["typecheck"],
        "kind": "upstream",
        "resources": "heavy",
        "shard": "kotlin",
    },
    "ktfmt": {
        "capabilities": ["format"],
        "jvm_entry": "com.facebook.ktfmt.cli.Main.main",
        "kind": "executable",
        "resources": "jvm_lint",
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
        "doc": "Additive Kotlin lint family aspect (detekt).",
        "shard": "kotlin",
    },
    "real_kotlin_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Kotlin typecheck family aspect (delegated kotlinc over rules_kotlin targets).",
        "requires": [kotlinc_check_aspect],
        "shard": "kotlin",
    },
}

HOOK_ORDER = ["kotlinc"]

HOOKS = {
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
