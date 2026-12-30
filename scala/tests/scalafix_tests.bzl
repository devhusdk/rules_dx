"""Analysis tests of the scalafix lint action."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core/quality:native_config.bzl", "dx_tool_config")
load("//scala:defs.bzl", "scala_library")
load("//scala/private/quality:scala.bzl", "real_scala_lint_aspect")

visibility("private")

def _compile_jars_only_impl(ctx):
    env = analysistest.begin(ctx)
    inputs = [
        file.short_path
        for action in analysistest.target_under_test(env).actions
        if action.mnemonic == "DxRealQualityLint"
        for file in action.inputs.to_list()
    ]
    dep = ctx.attr.dep[JavaInfo]
    for jar in dep.compile_jars.to_list():
        asserts.true(env, jar.short_path in inputs, "scalafix does not read the compile jar " + jar.short_path)
    for jar in dep.runtime_output_jars:
        asserts.false(env, jar.short_path in inputs, "scalafix reads the full jar " + jar.short_path + ", so every edit to it relints its dependents")
    return analysistest.end(env)

_compile_jars_only_test = analysistest.make(
    _compile_jars_only_impl,
    attrs = {"dep": attr.label(mandatory = True, providers = [JavaInfo], doc = "Dependency of the linted library.")},
    config_settings = {str(Label("//config:workspace")): str(Label("//core/quality/tests/fixtures/consumer_policy:shared_policy"))},
    extra_target_under_test_aspects = [real_scala_lint_aspect],
)

def scala_scalafix_tests(name, size = "small"):
    """Asserts scalafix lints a library against the compile jars of its dependencies."""
    dx_tool_config(
        name = name + "_config",
        testonly = True,
        src = "disable_syntax.scalafix.conf",
        tool = "scalafix",
    )
    scala_library(
        name = name + "_dep",
        testonly = True,
        srcs = ["ScalafixDep.scala"],
        tags = ["manual"],
    )
    scala_library(
        name = name + "_user",
        testonly = True,
        srcs = ["ScalafixUser.scala"],
        aspect_hints = [":" + name + "_config"],
        tags = ["manual"],
        deps = [":" + name + "_dep"],
    )
    _compile_jars_only_test(
        name = name,
        size = size,
        dep = ":" + name + "_dep",
        target_under_test = ":" + name + "_user",
    )
