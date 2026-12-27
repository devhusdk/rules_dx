"""Finds the scalafmt dialect of a Scala target."""

load("@rules_scala//scala:providers.bzl", "ScalaInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//java/private/quality:jvm_check.bzl", "upstream_check")
load(":scalac_check.bzl", "SCALA_TOOLCHAIN_TYPE")

visibility(["//scala/private/quality"])

ScalaDialectInfo = provider(
    doc = "The syntax a Scala target compiles.",
    fields = {"dialect": "string: the scalafmt name of the dialect."},
)

def _dialect(version, scalacopts):
    """Returns the scalafmt dialect of a Scala version and its compiler options."""
    if version.startswith("3."):
        return "scala3"
    source3 = any([option.startswith("-Xsource:3") for option in scalacopts])
    return "scala" + "".join(version.split(".")[:2]) + ("source3" if source3 else "")

def _scala_dialect_impl(target, ctx):
    attrs = ctx.rule.attr
    if hasattr(attrs, "upstream"):
        return upstream_check(attrs, ScalaDialectInfo)
    toolchain = ctx.toolchains[SCALA_TOOLCHAIN_TYPE]
    if ScalaInfo not in target or toolchain == None:
        return []
    return [ScalaDialectInfo(dialect = _dialect(toolchain.scala_version, toolchain.scalacopts + getattr(attrs, "scalacopts", [])))]

scala_dialect_aspect = aspect(
    implementation = _scala_dialect_impl,
    doc = "Finds the scalafmt dialect of a Scala target.",
    attr_aspects = ["upstream"],
    propagation_predicate = language_helper_admits("jvm"),
    toolchains = [config_common.toolchain_type(SCALA_TOOLCHAIN_TYPE, mandatory = False)],
)
