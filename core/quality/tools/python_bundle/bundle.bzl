"""Builds the relocatable archive of one core Python quality tool for one release platform."""

load("//core/modules:versions.bzl", "PYTHON_VERSION")

visibility("private")

_DEP_GROUP = "@rules_py//uv/private/constraints/dep_group:dep_group"

_DEP_GROUP_BASELINE = "@rules_py//uv/private/constraints/dep_group:baseline"

_PYTHON_VERSION_FLAG = "@rules_py//py/private/interpreter:python_version"

_WheelsInfo = provider(doc = "The wheels of a locked package and of everything it depends on.", fields = ["wheels"])

def _wheels_aspect_impl(_target, ctx):
    return [_WheelsInfo(wheels = depset(
        [ctx.rule.file.src] if ctx.rule.kind == "whl_install" else [],
        transitive = [dep[_WheelsInfo].wheels for dep in getattr(ctx.rule.attr, "deps", [])],
    ))]

_wheels_aspect = aspect(implementation = _wheels_aspect_impl, attr_aspects = ["deps"])

def _wheels_transition_impl(_settings, attr):
    return {
        "//command_line_option:platforms": [str(Label("//tools/platforms:" + attr.platform))],
        _DEP_GROUP: attr.dep_group,
        _DEP_GROUP_BASELINE: "",
        _PYTHON_VERSION_FLAG: PYTHON_VERSION,
    }

_wheels_transition = transition(
    implementation = _wheels_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms", _DEP_GROUP, _DEP_GROUP_BASELINE, _PYTHON_VERSION_FLAG],
)

def _impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".tar.gz")
    args = ctx.actions.args()
    args.add(out)
    args.add(ctx.executable._uv)
    args.add(ctx.attr.uv_platform)
    args.add(ctx.file.tool_main)
    args.add_all(ctx.files.tool_modules)
    args.add("--")
    wheels = ctx.attr.requirement[0][_WheelsInfo].wheels
    args.add_all(wheels)
    ctx.actions.run(
        executable = ctx.executable._script,
        arguments = [args],
        inputs = depset(ctx.files.tool_modules + [ctx.file.tool_main], transitive = [wheels]),
        tools = depset(
            [ctx.executable._uv, ctx.file._interpreter, ctx.file._pack],
            transitive = [ctx.attr._interpreter_files[DefaultInfo].files],
        ),
        outputs = [out],
        env = {"PACK_BUNDLE": ctx.file._pack.path, "PYTHON_EXEC": ctx.file._interpreter.path},
        mnemonic = "PythonToolBundle",
        progress_message = "Bundling %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

python_tool_bundle = rule(
    implementation = _impl,
    attrs = {
        "dep_group": attr.string(mandatory = True, doc = "The dependency group of the locked project that pins the tool."),
        "platform": attr.string(mandatory = True, doc = "The platform key the archive is for."),
        "requirement": attr.label(mandatory = True, aspects = [_wheels_aspect], cfg = _wheels_transition, doc = "The locked package the tool runs; the archive carries only its dependency closure."),
        "tool_main": attr.label(allow_single_file = True, mandatory = True, doc = "The <launcher>_main.py that dx_bundle_tool runs."),
        "tool_modules": attr.label_list(allow_files = [".py"], mandatory = True, doc = "The modules tool_main imports beside the locked packages, copied next to it."),
        "uv_platform": attr.string(mandatory = True, doc = "The uv --python-platform the wheels are locked for."),
        "_interpreter": attr.label(default = "//python:tool_interpreter", allow_single_file = True, cfg = "exec"),
        "_interpreter_files": attr.label(default = "//python:tool_interpreter_files", cfg = "exec"),
        "_pack": attr.label(default = ":pack_bundle.py", allow_single_file = True, cfg = "exec"),
        "_script": attr.label(default = ":build_bundle", executable = True, cfg = "exec"),
        "_uv": attr.label(default = "@dx_tools//:uv", executable = True, cfg = "exec"),
    },
)
