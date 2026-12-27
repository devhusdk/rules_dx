"""Julia API reference shards read from docstrings by the pinned Documenter.jl."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest_row")

visibility(["//tools/docs/julia"])

def _dirname(file):
    return file.dirname

def julia_shard_action(ctx, own, transitive_srcs, module, package, stem, driver, extract_tool):
    """Runs the Documenter driver and the extractor for one Julia library."""
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    rows = ctx.actions.args()
    rows.set_param_file_format("multiline")
    rows.add_all(own, map_each = srcs_manifest_row)
    ctx.actions.write(manifest, rows)
    paths = ctx.actions.declare_file(stem + ".load_path.txt")
    dirs = ctx.actions.args()
    dirs.set_param_file_format("multiline")
    dirs.add_all(transitive_srcs, map_each = _dirname, uniquify = True)
    ctx.actions.write(paths, dirs)

    doc_json = ctx.actions.declare_file(stem + ".doc.json")
    args = ctx.actions.args()
    args.add("--module", module)
    args.add("--own", manifest)
    args.add("--paths", paths)
    args.add("--out", doc_json)
    ctx.actions.run(
        executable = driver,
        arguments = [args],
        inputs = depset([manifest, paths], transitive = [own, transitive_srcs]),
        outputs = [doc_json],
        mnemonic = "DxDocsDocumenter",
        progress_message = "Reading Julia API docs for %{label}",
        use_default_shell_env = False,
    )

    shard = extract_shard_action(ctx, extract_tool, stem, "julia_extract", "Julia", [("--json", doc_json), ("--package", package)], [doc_json])
    return struct(groups = {"doc_json": depset([doc_json]), "srcs_manifest": depset([manifest])}, shard = shard)
