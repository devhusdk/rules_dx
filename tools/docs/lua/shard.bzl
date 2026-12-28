"""Lua API reference shards read from doc comments by the pinned LDoc."""

load("@dx_pins_data//:pins_data.bzl", "ARCHIVES")
load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility(["//tools/docs/lua"])

def lua_shard_action(ctx, modules, package, stem, runner, ldoc_main, ldoc, pl_init, penlight, filter, extract_tool):
    """Runs LDoc and the extractor for one Lua library."""
    modules = sorted(modules, key = lambda module: module[1].path)
    own = [f for _, f in modules]
    manifest = srcs_manifest(ctx, stem, own)
    config = ctx.actions.declare_file(stem + ".config.ld")
    ctx.actions.write(config, "file = {\n" + "".join(["  [[" + f.path + "]],\n" for f in own]) + "}\nignore = true\nformat = 'plain'\n")

    module_names = ctx.actions.declare_file(stem + ".modules.tsv")
    ctx.actions.write(module_names, "".join([f.path + "\t" + name + "\n" for name, f in modules]))

    ldoc_root = ldoc_main.dirname
    pl_root = pl_init.dirname[:-len("/pl")]
    lua_path = ";".join([
        ldoc_root + "/?.lua",
        pl_root + "/?.lua",
        pl_root + "/?/init.lua",
        filter.dirname + "/?.lua",
    ])

    doc_json = ctx.actions.declare_file(stem + ".doc.json")
    args = ctx.actions.args()
    args.add(lua_path)
    args.add(ldoc_main)
    args.add("--filter", "dx_ldoc_json.write")
    args.add("-c", config)
    args.add(own[0])
    ctx.actions.run(
        executable = runner,
        arguments = [args],
        inputs = depset(own + [manifest, module_names, config, filter], transitive = [ldoc, penlight]),
        outputs = [doc_json],
        mnemonic = "DxDocsLDoc",
        progress_message = "Reading Lua API docs for %{label}",
        use_default_shell_env = False,
        env = {
            "DX_LDOC_MODULES": module_names.path,
            "DX_LDOC_OUT": doc_json.path,
            "DX_LDOC_SRCS": manifest.path,
            "DX_LDOC_VERSION": ARCHIVES["dx_ldoc"]["version"],
        },
    )

    shard = extract_shard_action(ctx, extract_tool, stem, "lua_extract", "Lua", [("--json", doc_json), ("--package", package)], [doc_json])
    return struct(groups = {"doc_json": depset([doc_json]), "srcs_manifest": depset([manifest])}, shard = shard)
