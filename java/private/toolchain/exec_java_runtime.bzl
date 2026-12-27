"""Rule that forwards the Java runtime of the execution platform."""

load("@rules_java//java/common:java_common.bzl", "java_common")

visibility("private")

def _exec_java_runtime_impl(ctx):
    return [ctx.attr.runtime[java_common.JavaRuntimeInfo]]

exec_java_runtime = rule(
    implementation = _exec_java_runtime_impl,
    doc = "Exposes the `JavaRuntimeInfo` of `runtime` built for the execution platform.",
    attrs = {
        "runtime": attr.label(
            mandatory = True,
            cfg = "exec",
            providers = [java_common.JavaRuntimeInfo],
            doc = "Java runtime to forward; an alias with a select picks the execution platform's archive.",
        ),
    },
)
