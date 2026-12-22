"""A test that the scalac check compiles a scala_test against the ScalaTest jars rules_scala adds outside deps."""

load("//core/testing:defs.bzl", "starlark_test")
load("//java/private/quality:jvm_check.bzl", "JvmCheckInfo")
load("//scala/private/quality:scalac_check.bzl", "scalac_check_aspect")

visibility("private")

def _log_impl(ctx):
    return [DefaultInfo(files = depset([ctx.attr.target[JvmCheckInfo].log]))]

_log = rule(
    implementation = _log_impl,
    doc = "The scalac check log of a target.",
    attrs = {"target": attr.label(mandatory = True, aspects = [scalac_check_aspect], doc = "scala_test whose deps name no ScalaTest artifact.")},
)

def scalac_check_scalatest_test(name, target, size = "small"):
    """Declares a test that the scalac check of a scala_test that lists no ScalaTest dep passes with no diagnostics."""
    _log(name = name + "_log", target = target, testonly = True)
    starlark_test(
        name = name,
        file_checks = {":%s_log" % name: '"tool":"scalac","exit":0,"diagnostics":[]'},
        mode = "execution",
        size = size,
        testonly = True,
    )
