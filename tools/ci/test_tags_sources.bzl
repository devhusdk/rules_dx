"""Snapshots of the BUILD, .bzl and config files of the root module that tests read."""

visibility(["@dx_test_tags_sources//..."])

def _json(ctx, out, inputs, tool):
    args = ctx.actions.args()
    args.add(out)
    args.add_all(inputs, map_each = _entry)
    args.set_param_file_format("multiline")
    args.use_param_file("@%s", use_always = True)
    ctx.actions.run(
        outputs = [out],
        inputs = inputs,
        executable = tool,
        arguments = [args],
        mnemonic = "TestTagsSnapshot",
        progress_message = "Snapshotting %{output}",
    )
    return out

def _entry(file):
    return [file.short_path.partition("/snap/")[2].removesuffix(".snap"), file.path]

def _impl(ctx):
    _json(ctx, ctx.outputs.sources_json, ctx.files.sources, ctx.executable._snapshot)
    _json(ctx, ctx.outputs.files_json, ctx.files.files, ctx.executable._snapshot)
    ctx.actions.write(ctx.outputs.all_paths_json, json.encode(ctx.attr.paths))

test_tags_sources = rule(
    implementation = _impl,
    attrs = {
        "files": attr.label_list(allow_files = True, doc = "Config files whose text files.json holds."),
        "paths": attr.string_list(doc = "Every file path of the root module, written to all_paths.json."),
        "sources": attr.label_list(allow_files = True, doc = "BUILD and .bzl files whose text sources.json holds."),
        "_snapshot": attr.label(
            default = "//tools/ci:snapshot_bin",
            executable = True,
            cfg = "exec",
        ),
    },
    outputs = {
        "all_paths_json": "all_paths.json",
        "files_json": "files.json",
        "sources_json": "sources.json",
    },
    doc = "Writes sources.json, files.json and all_paths.json as cacheable actions.",
)
