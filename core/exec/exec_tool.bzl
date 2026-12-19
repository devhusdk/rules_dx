"""Forwards a target built for the execution platform, so that it shares the build of the same tool used in actions."""

visibility(["//..."])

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
