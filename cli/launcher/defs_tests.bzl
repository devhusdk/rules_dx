"""Analysis checks of the launch descriptors cli/launcher/defs.bzl writes."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "strip_exe")

visibility("private")

def _subcommand_descriptor_impl(ctx):
    env = analysistest.begin(ctx)
    lines = []
    for action in analysistest.target_actions(env):
        if any([output.basename.endswith(".launch") for output in action.outputs.to_list()]):
            lines = action.content.splitlines()
    asserts.equals(env, 2 + len(ctx.attr.extra_lines), len(lines), str(lines))
    if len(lines) >= 2:
        asserts.true(env, lines[0].startswith("program=") and strip_exe(lines[0]).endswith("/" + ctx.attr.program), str(lines))
        asserts.equals(env, "arg=" + ctx.attr.subcommand, lines[1])
        asserts.equals(env, ctx.attr.extra_lines, lines[2:])
    return analysistest.end(env)

dx_subcommand_test = analysistest.make(
    _subcommand_descriptor_impl,
    attrs = {
        "extra_lines": attr.string_list(doc = "The descriptor lines after the subcommand."),
        "program": attr.string(default = "dx", doc = "The file name of the program the descriptor runs."),
        "subcommand": attr.string(doc = "The subcommand the descriptor must pass."),
    },
)

def _off_tool_stub_impl(ctx):
    env = analysistest.begin(ctx)
    inputs = [f.basename for action in analysistest.target_actions(env) for f in action.inputs.to_list()]
    asserts.true(env, "off_tool_stub.launch" in inputs, str(inputs))
    asserts.equals(env, [], [name for name in inputs if name.endswith(".sh")])
    return analysistest.end(env)

off_tool_stub_test = analysistest.make(_off_tool_stub_impl)
