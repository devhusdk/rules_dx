"""The jars of a JVM tool as the JVM host loads them, whose System.exit ends the tool and not the host."""

load("@rules_java//java/common:java_common.bzl", "java_common")

visibility(["//java/tests", "//kotlin/tests/fixtures/kotlin_app/diagnostics", "//scala/private/quality/tools"])

def _hosted_jars_impl(ctx):
    inputs = ctx.attr.tool[java_common.JavaRuntimeClasspathInfo].runtime_classpath.to_list()
    outputs = []
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    for index, jar in enumerate(inputs):
        output = ctx.actions.declare_file("{}/{}/{}".format(ctx.label.name, index, jar.basename))
        args.add(jar, format = "input=%s")
        args.add(output, format = "output=%s")
        outputs.append(output)
    ctx.actions.run(
        executable = ctx.executable._jvm_host,
        arguments = ["jars", args],
        inputs = inputs,
        outputs = outputs,
        mnemonic = "DxHostedJars",
        execution_requirements = {"supports-path-mapping": "1"},
        progress_message = "Preparing the jars of %{label} for the JVM host",
    )
    return [DefaultInfo(files = depset(outputs))]

hosted_jars = rule(
    implementation = _hosted_jars_impl,
    doc = "Writes the runtime classpath of tool, in order, with every System.exit call bound to the JVM host.",
    attrs = {
        "tool": attr.label(cfg = "exec", mandatory = True, providers = [java_common.JavaRuntimeClasspathInfo], doc = "The java_binary of the tool."),
        "_jvm_host": attr.label(default = "@dx_prebuilt//:jvm_host", executable = True, cfg = "exec"),
    },
)
