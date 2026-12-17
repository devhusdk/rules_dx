"""Forwards an executable built for the execution platform, linked by the plain rules_rust linker where it is the linker wrapper."""

_LINKER_WRAPPER = "@rules_rust//rust/settings:toolchain_linker_wrapper"

def _plain_linker_impl(settings, attr):
    if attr.plain_linker:
        return {_LINKER_WRAPPER: Label("@rules_rust//rust/settings:no_toolchain_linker_wrapper")}
    return {_LINKER_WRAPPER: settings[_LINKER_WRAPPER]}

_plain_linker = transition(
    implementation = _plain_linker_impl,
    inputs = [_LINKER_WRAPPER],
    outputs = [_LINKER_WRAPPER],
)

def _linker_tool_impl(ctx):
    tool = ctx.attr.tool[DefaultInfo]
    return [DefaultInfo(
        files = depset([tool.files_to_run.executable]),
        runfiles = tool.default_runfiles,
    )]

linker_tool = rule(
    implementation = _linker_tool_impl,
    doc = "Exposes the executable `tool`, linked without the rules_rust linker wrapper when `plain_linker` is set.",
    cfg = _plain_linker,
    attrs = {
        "plain_linker": attr.bool(doc = "Whether `tool` is the linker wrapper of this configuration and so must not link through it.", mandatory = True),
        "tool": attr.label(doc = "Executable to expose.", cfg = "target", executable = True, mandatory = True),
    },
)

def _exec_tool_impl(ctx):
    tool = ctx.attr.tool[DefaultInfo]
    return [DefaultInfo(
        files = tool.files,
        runfiles = tool.default_runfiles,
    )]

exec_tool = rule(
    implementation = _exec_tool_impl,
    doc = "Exposes `tool` built for the execution platform.",
    attrs = {
        "tool": attr.label(doc = "Target to build for the execution platform.", cfg = "exec", mandatory = True),
    },
)
