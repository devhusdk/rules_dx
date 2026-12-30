"""Scala real quality aspects."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("@rules_scala//scala:semanticdb_provider.bzl", "SemanticdbInfo")
load("//core/quality:family_hooks.bzl", "LISTED_ONLY", "stage", "without")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/quality:real_core.bzl", "real_classpath", "real_config", "real_config_targets", "real_context", "real_make_aspect", "real_member")
load("//java/private/quality:jvm.bzl", "jvm_check_hook")
load(":dialect.bzl", "ScalaDialectInfo", "ScalafixToolInfo", "scala_dialect_aspect", "scalafix_tool_aspect")
load(":scalac_check.bzl", "ScalacCheckInfo", "scalac_check_aspect")

visibility(["//core/quality/testdata", "//scala/tests", "//tools/testing/conformance"])

TOOLS = {
    "scalac": {
        "capabilities": ["typecheck"],
        "kind": "upstream",
        "resources": "heavy",
    },
    "scalafix": {
        "capabilities": ["lint"],
        "jvm_entry": "scalafix.cli.Cli.main",
        "kind": "executable",
        "reads_configs": ["scalafmt"],
        "resources": "jvm_lint",
    },
    "scalafmt": {
        "capabilities": ["format"],
        "kind": "file",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_scala_format": {
        "doc": "Additive Scala format family aspect (scalafmt with the dialect of the target).",
        "requires": [scala_dialect_aspect],
    },
    "real_scala_lint": {
        "doc": "Additive Scala lint family aspect (scalafix with the Scala version of the target).",
        "requires": [scala_dialect_aspect, scalafix_tool_aspect],
    },
    "real_scala_typecheck": {
        "doc": "Additive Scala typecheck family aspect (delegated scalac over rules_scala targets).",
        "requires": [scalac_check_aspect],
    },
}

def _scalafix_context(target, what):
    """Returns the semanticdb jars scalafix reads for one target, in path order."""
    if SemanticdbInfo not in target or not target[SemanticdbInfo].semanticdb_enabled or not target[SemanticdbInfo].is_bundled_in_jar:
        fail(what + ": scalafix needs semanticdb bundled in the jar; set enable_semanticdb = True and semanticdb_bundle_in_jar = True on your scala_toolchain, or delete its register_toolchains line from MODULE.bazel to use the toolchain of rules_dx")
    owned = {}
    for output in target[JavaInfo].java_outputs:
        if output.class_jar != None:
            owned[output.class_jar.path] = output.class_jar
    if len(owned) == 0:
        fail(what + ": scalafix found no compiled jar for this target")
    return sorted(owned.values(), key = lambda f: f.path)

def _scalafix_classpath(java_info, owned):
    """The owned jars and the jars scalac compiled them against, so an edit that keeps a dependency's compile jar leaves the lint cached."""
    compile = [java_info.transitive_compile_time_jars]
    if java_info.compilation_info != None:
        compile.append(java_info.compilation_info.compilation_classpath)
    return real_classpath(owned = owned, compile = compile)

def _scalafix_hook(target, ctx, resolved, _capability, what, _shared):
    if JavaInfo not in target:
        return without(resolved, "scalafix", LISTED_ONLY)
    owned = _scalafix_context(target, what)
    tool_files = []
    inputs = []
    for index, jar in enumerate(owned):
        stage(tool_files, inputs, "dx-scalafix/owned/%d-%s" % (index, jar.basename), jar)
    for config in real_config_targets(ctx, ["scalafmt"], what).values():
        stage(tool_files, inputs, "dx-scalafix/scalafmt.conf", config[DxNativeConfigInfo].config)
    return real_context(
        tool = target[ScalafixToolInfo].tool,
        tool_files = tool_files,
        inputs = inputs,
        classpath = _scalafix_classpath(target[JavaInfo], owned),
        options = {"args": target[ScalaDialectInfo].scalafix_args},
    )

def _scalafmt_hook(target, _ctx, _resolved, _capability, _what, _shared):
    return real_context(options = {"dialect": target[ScalaDialectInfo].dialect if ScalaDialectInfo in target else "scala213"})

HOOK_ORDER = ["scalafmt", "scalafix", "scalac"]

HOOKS = {
    "scalafmt": _scalafmt_hook,
    "scalafix": _scalafix_hook,
    "scalac": jvm_check_hook("scalac", ScalacCheckInfo),
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "scala",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [],
)

MEMBER = real_member(_CFG)

real_scala_format_aspect = real_make_aspect(_CFG, "real_scala_format")

real_scala_lint_aspect = real_make_aspect(_CFG, "real_scala_lint")

real_scala_typecheck_aspect = real_make_aspect(_CFG, "real_scala_typecheck")
