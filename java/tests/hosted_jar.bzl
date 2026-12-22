"""The jar of a JVM tool as the jvm_host loads it: built without coverage, like every hosted tool."""

load("@rules_java//java/common:java_info.bzl", "JavaInfo")
load("//core:no_coverage.bzl", "no_coverage_transition")

visibility("private")

def _hosted_jar_impl(ctx):
    return [DefaultInfo(files = depset(ctx.attr.tool[0][JavaInfo].runtime_output_jars))]

hosted_jar = rule(
    implementation = _hosted_jar_impl,
    doc = "The runtime jar of tool built without coverage. The host loads a tool's jars over the platform class loader, which cannot see the JaCoCo runtime an instrumented class calls.",
    attrs = {"tool": attr.label(cfg = no_coverage_transition, mandatory = True, providers = [JavaInfo])},
)
