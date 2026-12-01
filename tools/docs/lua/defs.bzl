"""Lua API reference shards read from doc comments by the pinned LDoc."""

load("//core:rlocation.bzl", "repo_relative_path")
load("//core/private:pins_data.bzl", "ARCHIVES")
load("//lua/private:providers.bzl", "LuaInfo")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "srcs_manifest_line")

visibility(["//..."])

def lua_shard_action(ctx, own, package, stem, runner, ldoc_main, ldoc, pl_init, penlight, filter, extract_tool):
    """Runs LDoc and the extractor for one Lua library."""
    own = sorted([f for f in own if f.extension == "lua"], key = lambda f: f.path)
    if not own:
        fail("lua_doc_shard " + str(ctx.label) + ": lib lists no .lua srcs")
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(manifest, "".join([srcs_manifest_line(f.path, repo_relative_path(f.short_path), not f.is_source) for f in own]))
    config = ctx.actions.declare_file(stem + ".config.ld")
    ctx.actions.write(config, "file = {\n" + "".join(["  [[" + f.path + "]],\n" for f in own]) + "}\nignore = true\nformat = 'plain'\n")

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
        inputs = depset(own + [manifest, config, filter], transitive = [ldoc, penlight]),
        outputs = [doc_json],
        mnemonic = "DxDocsLDoc",
        progress_message = "Reading Lua API docs for %{label}",
        use_default_shell_env = False,
        env = {
            "DX_LDOC_OUT": doc_json.path,
            "DX_LDOC_SRCS": manifest.path,
            "DX_LDOC_VERSION": ARCHIVES["dx_ldoc"]["version"],
        },
    )

    shard = ctx.actions.declare_file(stem + ".ir.pb")
    extract = ctx.actions.args()
    extract.add("lua_extract")
    extract.add("--json", doc_json)
    extract.add("--package", package)
    extract.add("--out", shard)
    ctx.actions.run(
        executable = extract_tool,
        arguments = [extract],
        inputs = [doc_json],
        outputs = [shard],
        mnemonic = "DxDocsLuaExtract",
        toolchain = None,
        progress_message = "Extracting Lua API docs for %{label}",
    )
    return struct(shard = shard, doc_json = doc_json, manifest = manifest)

def _lua_doc_shard_impl(ctx):
    lib = ctx.attr.lib
    package = ctx.attr.package or lib.label.name
    action = lua_shard_action(
        ctx,
        lib[DefaultInfo].files.to_list(),
        package,
        ctx.label.name,
        ctx.executable._runner,
        ctx.file._ldoc_main,
        ctx.attr._ldoc[DefaultInfo].files,
        ctx.file._pl_init,
        ctx.attr._penlight[DefaultInfo].files,
        ctx.file._filter,
        ctx.executable._extract,
    )
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(
            doc_json = depset([action.doc_json]),
            srcs_manifest = depset([action.manifest]),
        ),
        DocsShardInfo(language = "lua", package = package, shard = action.shard),
    ]

docs_lua_shard = rule(
    doc = "Converts one Lua library's doc comments into a DocIr shard with LDoc.",
    implementation = _lua_doc_shard_impl,
    attrs = {
        "lib": attr.label(
            mandatory = True,
            providers = [LuaInfo],
            doc = "The documented lua_library; its own srcs are documented.",
        ),
        "package": attr.string(doc = "Package segment of the symbol ids; defaults to the name of lib."),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:lua_extract"),
            executable = True,
        ),
        "_filter": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/lua:dx_ldoc_json.lua"),
        ),
        "_ldoc": attr.label(
            cfg = "exec",
            default = Label("@dx_ldoc//:sources"),
        ),
        "_ldoc_main": attr.label(
            allow_single_file = True,
            cfg = "exec",
            default = Label("@dx_ldoc//:ldoc.lua"),
        ),
        "_penlight": attr.label(
            cfg = "exec",
            default = Label("@dx_penlight//:sources"),
        ),
        "_pl_init": attr.label(
            allow_single_file = True,
            cfg = "exec",
            default = Label("@dx_penlight//:lua/pl/init.lua"),
        ),
        "_runner": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//:ldoc_main"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)

def lua_doc_shard(name, lib, package = "", **kwargs):
    """Declares the DocIr shard of one Lua library."""
    docs_lua_shard(
        name = name,
        lib = lib,
        package = package,
        **kwargs
    )
