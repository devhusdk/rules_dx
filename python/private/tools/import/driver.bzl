"""Python scripts on the pinned interpreter, started by the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "script_launcher")

visibility(["//python/private/tools/import"])

def _python_driver_impl(ctx):
    runtime = ctx.attr._interpreter_files[DefaultInfo].files
    return [script_launcher(ctx, ctx.file._interpreter, ctx.file.driver, runtime, flags = ["-I", "-B"])]

python_driver = rule(
    implementation = _python_driver_impl,
    doc = "Runs one Python script with the standard library of the pinned Python and no shell.",
    attrs = dict({
        "driver": attr.label(allow_single_file = [".py"], mandatory = True, doc = "The script."),
        "_interpreter": attr.label(default = "//python:interpreter", allow_single_file = True),
        "_interpreter_files": attr.label(default = "//python:interpreter_files"),
    }, **NATIVE_LAUNCHER_ATTRS),
    executable = True,
)
