"""Scala real quality aspects."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_scala//scala:semanticdb_provider.bzl", "SemanticdbInfo")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")
load("//java/private/quality:jvm.bzl", "jvm_check_hook", "jvm_classpath")
load(":scalac_check.bzl", "scalac_check_aspect")

visibility(["//core/quality/testdata", "//scala/tests", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "scalac": {
        "capabilities": ["typecheck"],
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "scala",
        "split_typecheck": True,
    },
    "scalafix": {
        "capabilities": ["lint"],
        "config": real_config_flag("//config:config_scalafix"),
        "engine": "split",
        "kind": "executable",
        "resources": "jvm_lint",
        "shard": "scala",
    },
    "scalafmt": {
        "capabilities": ["format"],
        "config": real_config_flag("//config:config_scalafmt"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "scala",
    },
}

SHARD_SPECS = {
    "real_scala_format": {
        "capability": "format",
        "doc": "Additive Scala format family aspect (scalafmt).",
        "shard": "scala",
    },
    "real_scala_lint": {
        "capability": "lint",
        "doc": "Additive Scala lint family aspect (Scalafix; target-coupled via SemanticdbInfo and JavaInfo).",
        "shard": "scala",
    },
    "real_scala_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Scala typecheck family aspect (delegated scalac over Scala 2.13 and 3.3+ rules_scala targets).",
        "requires": [scalac_check_aspect],
        "shard": "scala",
    },
}

def _scalafix_context(target, what):
    """Returns the semanticdb jars scalafix reads for one target, in path order."""
    if SemanticdbInfo not in target or not target[SemanticdbInfo].semanticdb_enabled or not target[SemanticdbInfo].is_bundled_in_jar:
        fail(what + ": scalafix needs semanticdb bundled in the jar; add register_toolchains(\"@rules_dx//scala/private/toolchain/hub:all\") to MODULE.bazel, or set enable_semanticdb = True and semanticdb_bundle_in_jar = True on your own scala_toolchain")
    owned = {}
    for output in target[JavaInfo].java_outputs:
        if output.class_jar != None:
            owned[output.class_jar.path] = output.class_jar
    if len(owned) == 0:
        fail(what + ": scalafix found no compiled jar for this target")
    return sorted(owned.values(), key = lambda f: f.path)

def _scalafix_hook(target, _ctx, resolved, _capability, what, _shared):
    if JavaInfo not in target:
        return without(resolved, "scalafix")
    owned = _scalafix_context(target, what)
    tool_files = []
    inputs = []
    for index, jar in enumerate(owned):
        stage(tool_files, inputs, "dx-scalafix/owned/%d-%s" % (index, jar.basename), jar)
    return real_context(tool_files = tool_files, inputs = inputs, classpath = jvm_classpath(target[JavaInfo], owned))

HOOK_ORDER = ["scalafix", "scalac"]

HOOKS = {
    "scalafix": _scalafix_hook,
    "scalac": jvm_check_hook("scalac"),
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [],
)

MEMBER = real_member(_CFG)

real_scala_format_aspect = real_make_aspect(_CFG, "real_scala_format")

real_scala_lint_aspect = real_make_aspect(_CFG, "real_scala_lint")

real_scala_typecheck_aspect = real_make_aspect(_CFG, "real_scala_typecheck")
