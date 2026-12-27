"""D API reference shards from the pinned LDC compiler's ddoc JSON."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action", "srcs_manifest")

visibility(["//tools/docs/d"])

D_TOOLCHAIN = str(Label("@rules_d//d:toolchain_type"))

def d_shard_action(ctx, info, own, package, config, stem, extract_tool):
    """Runs `ldc2 -D -X` over a D library's own sources and extracts its DocIr shard."""
    own = sorted(own, key = lambda f: f.path)
    toolchain = ctx.toolchains[D_TOOLCHAIN].d_toolchain_info
    compiler = toolchain.d_compiler[DefaultInfo].files_to_run
    manifest = srcs_manifest(ctx, stem, own)

    api_json = ctx.actions.declare_file(stem + ".api.json")
    html = ctx.actions.declare_file(stem + ".ddoc.html")
    args = ctx.actions.args()
    args.add("-o-")
    args.add("-D")
    args.add(html, format = "-Df=%s")
    args.add("-X")
    args.add(api_json, format = "-Xf=%s")
    args.add_all(info.imports, format_each = "-I%s", uniquify = True)
    args.add_all(info.versions, format_each = "-version=%s", uniquify = True)
    args.add_all(own)
    ctx.actions.run(
        executable = compiler,
        arguments = [args],
        inputs = depset(own, transitive = [info.interface_srcs, ctx.toolchains[D_TOOLCHAIN].default.files]),
        tools = [compiler],
        outputs = [api_json, html],
        mnemonic = "DxDocsDdoc",
        toolchain = D_TOOLCHAIN,
        progress_message = "Reading D API docs for %{label}",
        use_default_shell_env = False,
    )

    flags = [
        ("--api", api_json),
        ("--sources", manifest),
        ("--package", package),
    ] + ([("--config", config)] if config else [])
    shard = extract_shard_action(ctx, extract_tool, stem, "d_extract", "D", flags, depset(own + [api_json, manifest]))
    return struct(groups = {"api_json": depset([api_json]), "srcs_manifest": depset([manifest])}, shard = shard)
