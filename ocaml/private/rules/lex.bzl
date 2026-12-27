"""The ocaml_lex rule: generates an OCaml lexer from an ocamllex source."""

visibility(["//ocaml/private"])

def _ocaml_lex_impl(ctx):
    toolchain = ctx.toolchains[Label("//ocaml:toolchain_type")]
    args = ctx.actions.args()
    args.add_all(ctx.attr.opts)
    args.add("-o", ctx.outputs.out)
    args.add("-q")
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = toolchain.ocamllex,
        arguments = [args],
        inputs = [ctx.file.src],
        outputs = [ctx.outputs.out],
        tools = toolchain.ocamllex_files,
        mnemonic = "OcamlLex",
        progress_message = "Generating lexer %{output}",
    )
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

ocaml_lex = rule(
    implementation = _ocaml_lex_impl,
    doc = "Generates an OCaml source file from one ocamllex `.mll` file.",
    attrs = {
        "src": attr.label(allow_single_file = [".mll"], doc = "The .mll source."),
        "out": attr.output(mandatory = True, doc = "The generated .ml file."),
        "opts": attr.string_list(doc = "Extra ocamllex options."),
    },
    toolchains = [Label("//ocaml:toolchain_type")],
)
