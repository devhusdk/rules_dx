"""Gives the target configuration the exec msvc_lib, which rules_rust reads in the target configuration."""

visibility("private")

def _librarian_tool_impl(ctx):
    return [DefaultInfo(
        files = depset([ctx.executable.tool]),
        runfiles = ctx.runfiles([ctx.executable.tool]).merge(ctx.attr.tool[DefaultInfo].default_runfiles),
    )]

librarian_tool = rule(
    implementation = _librarian_tool_impl,
    doc = "Builds the msvc_lib `tool` for the exec platform and exposes it.",
    attrs = {
        "tool": attr.label(doc = "The msvc_lib executable.", cfg = "exec", executable = True, mandatory = True),
    },
)
