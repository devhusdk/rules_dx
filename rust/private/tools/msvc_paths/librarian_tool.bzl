"""Gives the exec msvc_lib the file name that dx and cc-rs both need."""

visibility("private")

def _librarian_tool_impl(ctx):
    librarian = ctx.actions.declare_file(ctx.label.name + "/msvc_lib.exe")
    ctx.actions.symlink(output = librarian, target_file = ctx.executable.tool, is_executable = True)
    return [DefaultInfo(
        files = depset([librarian]),
        runfiles = ctx.runfiles([ctx.executable.tool]).merge(ctx.attr.tool[DefaultInfo].default_runfiles),
    )]

librarian_tool = rule(
    implementation = _librarian_tool_impl,
    doc = "Exposes the exec `tool` as `msvc_lib.exe`: dx picks the tool to run by the file name.",
    attrs = {
        "tool": attr.label(doc = "The msvc_lib executable.", cfg = "exec", executable = True, mandatory = True),
    },
)
