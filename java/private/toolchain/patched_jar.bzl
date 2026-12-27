"""Rule that recompiles patched sources into a copy of a prebuilt jar."""

load("@rules_java//java/common:java_common.bzl", "java_common")

visibility("private")

def _patched_jar_impl(ctx):
    runtime = ctx.attr.runtime[java_common.JavaRuntimeInfo]
    out = ctx.actions.declare_file(ctx.label.name + ".jar")
    args = ctx.actions.args()
    args.add(ctx.file._patch_jar)
    args.add(ctx.file.jar)
    args.add(out)
    args.add(ctx.attr.release)
    args.add_all(ctx.files.srcs)
    ctx.actions.run(
        executable = runtime.java_executable_exec_path,
        arguments = [args],
        inputs = depset([ctx.file._patch_jar, ctx.file.jar] + ctx.files.srcs, transitive = [runtime.files]),
        outputs = [out],
        mnemonic = "PatchJar",
        progress_message = "Patching %{label}",
    )
    return [DefaultInfo(files = depset([out]), executable = out)]

patched_jar = rule(
    implementation = _patched_jar_impl,
    doc = "Copies `jar` with the classes of `srcs` compiled against it and the JDK packages its manifest exports, written as `<name>.jar`.",
    executable = True,
    attrs = {
        "jar": attr.label(mandatory = True, allow_single_file = [".jar"], doc = "Prebuilt jar to patch."),
        "release": attr.string(mandatory = True, doc = "Java release that `srcs` are written in and compiled for."),
        "srcs": attr.label_list(mandatory = True, allow_files = [".java"], doc = "Sources whose classes replace the jar's."),
        # A pinned runtime, not current_java_runtime: in the exec configuration that follows
        # --tool_java_runtime_version, which defaults to a JDK older than `release`.
        "runtime": attr.label(
            mandatory = True,
            cfg = "exec",
            providers = [java_common.JavaRuntimeInfo],
            doc = "Java runtime that compiles `srcs`, for example `@rules_java//toolchains:remotejdk_25`; must support `release`.",
        ),
        "_patch_jar": attr.label(default = ":src/dx/toolchain/PatchJar.java", allow_single_file = True),
    },
)
