"""Tests of the scalac check: the ScalaTest jars rules_scala adds outside deps, and every supported Scala version."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/testing:defs.bzl", "starlark_test")
load("//java/private/quality:jvm_check.bzl", "JvmCheckInfo")
load("//scala:defs.bzl", "scala_library")
load("//scala/private/quality:scalac_check.bzl", "scalac_check_aspect")
load("//scala/private/toolchain:releases.bzl", "SCALA_RELEASES", "version_suffix")

visibility("private")

_CLEAN = '"tool":"scalac","exit":0,"diagnostics":[]'

def _log_impl(ctx):
    return [DefaultInfo(files = depset([ctx.attr.target[JvmCheckInfo].log]))]

_log = rule(
    implementation = _log_impl,
    doc = "The scalac check log of a target.",
    attrs = {"target": attr.label(mandatory = True, aspects = [scalac_check_aspect], doc = "Scala target to check.")},
)

def scalac_check_scalatest_test(name, target, size = "small"):
    """Declares a test that the scalac check of a scala_test that lists no ScalaTest dep passes with no diagnostics."""
    _log(name = name + "_log", target = target, testonly = True)
    starlark_test(
        name = name,
        file_checks = {":%s_log" % name: _CLEAN},
        mode = "execution",
        size = size,
        testonly = True,
    )

def scalac_check_version_test(name, clean, size = "small"):
    """Declares a test that the scalac check of every supported Scala version accepts `clean` + version suffix + `_test` and reports a wart."""
    write_file(
        name = name + "_null_source",
        testonly = True,
        out = name + "_sources/Null.scala",
        content = ["object Holder { val held: String = null }", ""],
    )
    file_checks = {}
    for version in SCALA_RELEASES:
        prefix = name + version_suffix(version)
        scala_library(
            name = prefix + "_null",
            testonly = True,
            srcs = [":" + name + "_null_source"],
            scala_version = version,
            tags = ["manual"],
        )
        _log(name = prefix + "_null_log", target = ":" + prefix + "_null", testonly = True)
        _log(name = prefix + "_clean_log", target = clean + version_suffix(version) + "_test", testonly = True)
        file_checks[":" + prefix + "_null_log"] = "[wartremover:Null]"
        file_checks[":" + prefix + "_clean_log"] = _CLEAN
    starlark_test(
        name = name,
        file_checks = file_checks,
        mode = "execution",
        size = size,
        testonly = True,
    )
