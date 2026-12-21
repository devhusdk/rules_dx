"""Rule that exposes the selected Java runtime's files and java executable to one target."""

load("@rules_java//java/common:java_common.bzl", "java_common")

visibility("private")

def java_launcher(ctx, runtime):
    """Returns the java executable File among a JavaRuntimeInfo's files, or fails naming the missing path."""
    for f in runtime.files.to_list():
        if f.path == runtime.java_executable_exec_path:
            return f
    fail(ctx.label.name + ": the JDK has no file at " + runtime.java_executable_exec_path)

def _impl(ctx):
    runtime = ctx.attr._runtime[java_common.JavaRuntimeInfo]
    files = runtime.files
    java = [java_launcher(ctx, runtime)]
    return [
        DefaultInfo(
            files = files,
            runfiles = ctx.runfiles(transitive_files = files),
        ),
        OutputGroupInfo(java = depset(java)),
        runtime,
        platform_common.TemplateVariableInfo({
            "JAVA_ROOTPATH": runtime.java_executable_runfiles_path,
        }),
    ]

java_runtime_files = rule(
    implementation = _impl,
    doc = "Provides the JDK that `--java_runtime_version` selects, with its java executable as output group `java`.",
    attrs = {
        "_runtime": attr.label(
            default = "@bazel_tools//tools/jdk:current_java_runtime",
            providers = [java_common.JavaRuntimeInfo],
        ),
    },
)
