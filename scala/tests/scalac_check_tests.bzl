"""Tests of the scalac check: the ScalaTest jars rules_scala adds outside deps, and every supported Scala version."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/testing:defs.bzl", "starlark_test")
load("//scala:defs.bzl", "scala_library", "scala_test")
load("//scala/private/quality:scalac_check.bzl", "ScalacCheckInfo", "scalac_check_aspect")
load("//scala/private/toolchain:releases.bzl", "SCALA_RELEASES", "version_suffix")

visibility("private")

SCALAC_CHECK_CLEAN = '"tool":"scalac","exit":0,"diagnostics":[]'

def _log_impl(ctx):
    return [DefaultInfo(files = depset([ctx.attr.target[ScalacCheckInfo].log]))]

scalac_check_log = rule(
    implementation = _log_impl,
    doc = "The scalac check log of a target.",
    attrs = {"target": attr.label(mandatory = True, aspects = [scalac_check_aspect], doc = "Scala target to check.")},
)

def scalac_check_scalatest_test(name, target, size = "small"):
    """Declares a test that the scalac check of a scala_test that lists no ScalaTest dep passes with no diagnostics."""
    scalac_check_log(name = name + "_log", target = target, testonly = True)
    starlark_test(
        name = name,
        file_checks = {":%s_log" % name: SCALAC_CHECK_CLEAN},
        mode = "execution",
        size = size,
        testonly = True,
    )

def scalac_check_version_test(name, clean, size = "small"):
    """Declares a test that the scalac check of every supported Scala version accepts `clean` + version suffix + `_test`, a defaulted generic argument and a higher-kinded type argument, reports a wart, and lets a test leave a value unused."""
    write_file(
        name = name + "_null_source",
        testonly = True,
        out = name + "_sources/Null.scala",
        content = ["object Holder { val held: String = null }", ""],
    )
    write_file(
        name = name + "_defaulting_source",
        testonly = True,
        out = name + "_sources/Defaulting.scala",
        content = [
            "object Defaulting {",
            "  def first[A, B](a: A, b: B, repeats: Int = 1): A = if (repeats > b.hashCode) a else a",
            "}",
            "",
        ],
    )
    write_file(
        name = name + "_defaulted_source",
        testonly = True,
        out = name + "_sources/Defaulted.scala",
        content = ["object Defaulted { val both: Int = Defaulting.first(1, 2) }", ""],
    )
    write_file(
        name = name + "_higher_kinded_source",
        testonly = True,
        out = name + "_sources/Greeter.scala",
        content = [
            "trait Greeter[F[_]] {",
            "  def greet(name: String): F[String]",
            "}",
            "",
            "object Greeter {",
            "  def twice[F[_]](g: Greeter[F]): Greeter[F] = g",
            "",
            "  def build[F[_]](g: Greeter[F]): F[String] = {",
            "    val both = twice(g)",
            "    both.greet(\"anna\")",
            "  }",
            "}",
            "",
        ],
    )
    write_file(
        name = name + "_statement_source",
        testonly = True,
        out = name + "_sources/StatementSpec.scala",
        content = [
            "class StatementSpec extends org.scalatest.funsuite.AnyFunSuite {",
            "  test(\"appends\") {",
            "    new java.lang.StringBuilder().append(\"a\")",
            "    assert(true)",
            "  }",
            "}",
            "",
        ],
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
        scalac_check_log(name = prefix + "_null_log", target = ":" + prefix + "_null", testonly = True)
        scala_library(
            name = prefix + "_defaulting",
            testonly = True,
            srcs = [":" + name + "_defaulting_source"],
            scala_version = version,
            tags = ["manual"],
        )
        scala_library(
            name = prefix + "_defaulted",
            testonly = True,
            srcs = [":" + name + "_defaulted_source"],
            scala_version = version,
            deps = [":" + prefix + "_defaulting"],
            tags = ["manual"],
        )
        scalac_check_log(name = prefix + "_defaulted_log", target = ":" + prefix + "_defaulted", testonly = True)
        file_checks[":" + prefix + "_defaulted_log"] = SCALAC_CHECK_CLEAN
        scala_library(
            name = prefix + "_higher_kinded",
            testonly = True,
            srcs = [":" + name + "_higher_kinded_source"],
            scala_version = version,
            scalacopts = ["-language:higherKinds"],
            tags = ["manual"],
        )
        scalac_check_log(name = prefix + "_higher_kinded_log", target = ":" + prefix + "_higher_kinded", testonly = True)
        file_checks[":" + prefix + "_higher_kinded_log"] = SCALAC_CHECK_CLEAN
        scala_test(
            name = prefix + "_statement",
            srcs = [":" + name + "_statement_source"],
            scala_version = version,
            tags = ["manual"],
        )
        scalac_check_log(name = prefix + "_statement_log", target = ":" + prefix + "_statement", testonly = True)
        file_checks[":" + prefix + "_statement_log"] = SCALAC_CHECK_CLEAN
        scalac_check_log(name = prefix + "_clean_log", target = clean + version_suffix(version) + "_test", testonly = True)
        file_checks[":" + prefix + "_null_log"] = "[wartremover:Null]"
        file_checks[":" + prefix + "_clean_log"] = SCALAC_CHECK_CLEAN
    starlark_test(
        name = name,
        file_checks = file_checks,
        mode = "execution",
        size = size,
        testonly = True,
    )
