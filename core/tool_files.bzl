"""Rule that lists a tool together with the files it needs to run."""

visibility(["//core/tests", "//python", "//rust"])

def _tool_files_impl(ctx):
    tool = ctx.file.tool
    companions = [file for file in ctx.files.files if file != tool]
    return [DefaultInfo(files = depset([tool], order = "postorder", transitive = [depset(companions)]))]

tool_files = rule(
    implementation = _tool_files_impl,
    doc = "Lists files and then the tool as the default outputs, so that `dx tool_resolve` builds them all and finds the tool in the last place.",
    attrs = {
        "files": attr.label_list(mandatory = True, allow_files = True, doc = "The files the tool needs to run. They may name the tool too."),
        "tool": attr.label(mandatory = True, allow_single_file = True, doc = "The tool's own file."),
    },
)
