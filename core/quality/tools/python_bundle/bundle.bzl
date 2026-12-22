"""Builds the relocatable archive of one core Python quality tool for one release platform."""

visibility("private")

def _impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".tar.gz")
    args = ctx.actions.args()
    args.add(out)
    args.add(ctx.executable._uv)
    args.add(ctx.attr.uv_platform)
    args.add(ctx.file.project.dirname)
    args.add(ctx.attr.package)
    args.add(ctx.file.tool_main)
    args.add_all(ctx.files.tool_modules)
    ctx.actions.run(
        executable = ctx.executable._script,
        arguments = [args],
        inputs = ctx.files.tool_modules + [ctx.file.lock_file, ctx.file.project, ctx.file.tool_main],
        tools = depset(
            [ctx.executable._uv, ctx.file._interpreter, ctx.file._pack],
            transitive = [ctx.attr._interpreter_files[DefaultInfo].files],
        ),
        outputs = [out],
        env = {"PACK_BUNDLE": ctx.file._pack.path, "PYTHON_EXEC": ctx.file._interpreter.path},
        execution_requirements = {"requires-network": "1"},
        mnemonic = "PythonToolBundle",
        progress_message = "Bundling %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

python_tool_bundle = rule(
    implementation = _impl,
    attrs = {
        "lock_file": attr.label(allow_single_file = True, mandatory = True, doc = "The uv.lock beside project."),
        "package": attr.string(mandatory = True, doc = "The locked PyPI package the tool runs; the archive carries only its dependency closure."),
        "project": attr.label(allow_single_file = True, mandatory = True, doc = "The pyproject.toml whose lock pins the tool."),
        "tool_main": attr.label(allow_single_file = True, mandatory = True, doc = "The <launcher>_main.py that dx_bundle_tool runs."),
        "tool_modules": attr.label_list(allow_files = [".py"], mandatory = True, doc = "The modules tool_main imports beside the locked packages, copied next to it."),
        "uv_platform": attr.string(mandatory = True, doc = "The uv --python-platform the wheels are locked for."),
        "_interpreter": attr.label(default = "//python:interpreter", allow_single_file = True, cfg = "exec"),
        "_interpreter_files": attr.label(default = "//python:interpreter_files", cfg = "exec"),
        "_pack": attr.label(default = ":pack_bundle.py", allow_single_file = True, cfg = "exec"),
        "_script": attr.label(default = ":build_bundle", executable = True, cfg = "exec"),
        "_uv": attr.label(default = "@dx_tools//:uv", executable = True, cfg = "exec"),
    },
)
