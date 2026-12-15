"""A test that the scalac check compiles a scala_test against the ScalaTest jars rules_scala adds outside deps."""

load("//java/private/quality:jvm_check.bzl", "JvmCheckInfo")
load("//scala/private/quality:scalac_check.bzl", "scalac_check_aspect")

def _impl(ctx):
    log = ctx.attr.target[JvmCheckInfo].log
    script = ctx.actions.declare_file(ctx.label.name + ".sh")

    # An unresolved org.scalatest import shows up as "object scalatest is not
    # a member of package org" and "not found: type AnyFlatSpec"; any other
    # diagnostic of the target is out of scope here.
    ctx.actions.write(script, """#!/bin/sh
set -eu
cd "$TEST_SRCDIR/${{TEST_WORKSPACE:-_main}}"
grep -F -q '"tool":"scalac"' {log}
if grep -F -e scalatest -e AnyFlatSpec {log}; then
  echo "scalac check did not resolve ScalaTest for the scala_test" >&2
  exit 1
fi
""".format(log = log.short_path), is_executable = True)
    return [DefaultInfo(executable = script, runfiles = ctx.runfiles(files = [log]))]

scalac_check_scalatest_test = rule(
    implementation = _impl,
    doc = "Fails when the scalac check log of a scala_test that lists no ScalaTest dep reports ScalaTest as unresolved.",
    test = True,
    attrs = {"target": attr.label(mandatory = True, aspects = [scalac_check_aspect], doc = "scala_test whose deps name no ScalaTest artifact.")},
)
