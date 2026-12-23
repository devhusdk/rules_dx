"""An action with the default environment that records what it sees of the host, in the target and in the exec configuration."""

visibility("private")

_PYTHON = "@bazel_tools//tools/python:toolchain_type"

def _clock_probe_impl(ctx):
    runtime = ctx.toolchains[_PYTHON].py3_runtime
    report = ctx.actions.declare_file(ctx.label.name + ".txt")
    bytecode = ctx.actions.declare_file(ctx.label.name + ".pyc")
    ctx.actions.run(
        executable = runtime.interpreter,
        arguments = [ctx.actions.args().add_all([ctx.file._script, report, bytecode])],
        inputs = [ctx.file._script],
        tools = [runtime.files],
        outputs = [report, bytecode],
        mnemonic = "ClockProbe",
        toolchain = _PYTHON,
        use_default_shell_env = True,
    )
    return [DefaultInfo(files = depset([report, bytecode]))]

clock_probe = rule(
    implementation = _clock_probe_impl,
    attrs = {"_script": attr.label(default = ":clock_probe.py", allow_single_file = True)},
    toolchains = [_PYTHON],
)

def _exec_copy_impl(ctx):
    copies = []
    for src in ctx.files.src:
        copy = ctx.actions.declare_file(ctx.label.name + "." + src.extension)
        ctx.actions.symlink(output = copy, target_file = src)
        copies.append(copy)
    return [DefaultInfo(files = depset(copies))]

exec_copy = rule(
    implementation = _exec_copy_impl,
    doc = "The outputs of src built in the exec configuration, under a name of their own.",
    attrs = {"src": attr.label(mandatory = True, cfg = "exec")},
)
