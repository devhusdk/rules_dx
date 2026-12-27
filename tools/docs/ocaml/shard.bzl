"""OCaml API reference shards read from typed trees by the pinned odoc."""

load("//core:quality_pins.bzl", "ODOC_VERSION")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")
load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility(["//tools/docs/ocaml"])

ODOC_CONFIG = "odoc=" + ODOC_VERSION

def ocaml_typed_trees(info):
    """Returns the typed tree odoc reads for each module of an OCamlCmtInfo: the .cmti, else the .cmt, once per module name."""
    chosen = {}
    for entry in info.owned:
        for tree in [entry.cmt, entry.cmti]:
            if tree == None:
                continue
            name = tree.basename[:-len("." + tree.extension)]
            if name not in chosen or tree.extension == "cmti":
                chosen[name] = tree
    return [chosen[name] for name in sorted(chosen)]

def ocaml_odoc_available(tool):
    """Returns whether an odoc tool attribute is the real executable and not the unavailable stub."""
    return DxUnavailableToolInfo not in tool

def ocaml_shard_action(ctx, trees, package, config, stem, odoc, extract_tool):
    """Runs odoc compile, link and html-generate and the DocIr extractor for typed trees."""
    compiled = []
    for tree in trees:
        name = tree.basename[:-len("." + tree.extension)]
        out = ctx.actions.declare_file(stem + ".odoc/" + name + ".odoc")
        ctx.actions.run(
            executable = odoc,
            arguments = ["compile", "--package", package, "-o", out.path, tree.path],
            inputs = [tree],
            outputs = [out],
            mnemonic = "DxDocsOdocCompile",
            progress_message = "Compiling OCaml API docs for %{label}",
            use_default_shell_env = False,
        )
        compiled.append(out)
    html = []
    for odoc_file in compiled:
        name = odoc_file.basename[:-len(".odoc")]
        linked = ctx.actions.declare_file(stem + ".odocl/" + name + ".odocl")
        ctx.actions.run(
            executable = odoc,
            arguments = ["link", "-I", compiled[0].dirname, odoc_file.path, "-o", linked.path],
            inputs = compiled,
            outputs = [linked],
            mnemonic = "DxDocsOdocLink",
            progress_message = "Linking OCaml API docs for %{label}",
            use_default_shell_env = False,
        )
        pages = ctx.actions.declare_directory(stem + ".html/" + name)
        ctx.actions.run(
            executable = odoc,
            arguments = ["html-generate", "--as-json", "-o", pages.path, linked.path],
            inputs = [linked],
            outputs = [pages],
            mnemonic = "DxDocsOdocHtml",
            progress_message = "Generating OCaml API pages for %{label}",
            use_default_shell_env = False,
        )
        html.append(pages)

    flags = [("--html", pages.path) for pages in html] + [("--package", package)] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "ocaml_extract", "OCaml", flags, html)
    return struct(groups = {"html": depset(html)}, shard = shard)
