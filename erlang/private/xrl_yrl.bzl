"""erlang_xrl_yrl: Erlang sources generated from leex and yecc grammars."""

load(":compile.bzl", "DRIVER_ATTRS", "dirname", "erlc_action", "out_dir")

visibility("public")

_EXEC_TOOLCHAIN_TYPE = Label("//erlang:exec_toolchain_type")

def _erlang_xrl_yrl_impl(ctx):
    outs = ctx.outputs.outs
    out_dir(ctx, outs)
    args = ctx.actions.args()
    args.add(ctx.file._driver)
    args.add_all(outs[:1], map_each = dirname, format_each = "--out=%s")
    args.add("--opt=+deterministic")
    args.add("--")
    args.add_all(ctx.files.srcs)
    erlc_action(ctx, "ERLC", args, depset(ctx.files.srcs), outs)
    return [DefaultInfo(files = depset(outs))]

erlang_xrl_yrl = rule(
    implementation = _erlang_xrl_yrl_impl,
    doc = "Generates Erlang sources from leex .xrl and yecc .yrl files with erlc.",
    attrs = dict({
        "srcs": attr.label_list(mandatory = True, allow_files = [".xrl", ".yrl"], doc = "The .xrl and .yrl files."),
        "outs": attr.output_list(mandatory = True, doc = "The generated .erl files, all in one directory."),
    }, **DRIVER_ATTRS),
    provides = [DefaultInfo],
    toolchains = [_EXEC_TOOLCHAIN_TYPE],
)
