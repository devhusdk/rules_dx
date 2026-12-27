"""The Paths_<package> module that Cabal makes, from the .cabal file."""

visibility("private")

def _cabal_paths_module_impl(ctx):
    package = ctx.file.src.basename.removesuffix(".cabal")
    module = "Paths_" + package.replace("-", "_")
    out = ctx.actions.declare_file(module + ".hs")
    ctx.actions.run(
        executable = ctx.executable._writer,
        arguments = [ctx.actions.args().add("haskell_cabal_paths").add(ctx.file.src).add(module).add(out)],
        inputs = [ctx.file.src],
        outputs = [out],
        mnemonic = "DxCabalPaths",
        progress_message = "Writing " + module + " for %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

cabal_paths_module = rule(
    implementation = _cabal_paths_module_impl,
    doc = "Writes the source of the Paths_<package> module of one .cabal file.",
    attrs = {
        "src": attr.label(doc = "The .cabal file.", mandatory = True, allow_single_file = [".cabal"]),
        "_writer": attr.label(default = Label("@dx_prebuilt//dx:haskell_cabal_paths"), executable = True, cfg = "exec"),
    },
)
