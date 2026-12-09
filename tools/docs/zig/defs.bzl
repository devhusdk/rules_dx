"""Zig API reference shards from the pinned compiler's own parser (`std.zig.Ast`)."""

load("@rules_zig//zig/private/providers:zig_module_info.bzl", "ZigModuleInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "direct_srcs", "direct_srcs_aspect", "srcs_manifest_line")

visibility(["//..."])

def zig_shard_action(ctx, own, package, config, stem, dump_tool, extract_tool):
    """Dumps a Zig library's own sources with `std.zig.Ast` and extracts its DocIr shard."""
    manifest = ctx.actions.declare_file(stem + ".srcs.tsv")
    ctx.actions.write(manifest, "".join([srcs_manifest_line(f.path, repo_relative_path(f.short_path), not f.is_source) for f in own]))

    dump = ctx.actions.declare_file(stem + ".dump.json")
    args = ctx.actions.args()
    args.add("--out", dump)
    args.add_all(own)
    ctx.actions.run(
        executable = dump_tool,
        arguments = [args],
        inputs = own,
        outputs = [dump],
        mnemonic = "DxDocsZigDump",
        toolchain = None,
        progress_message = "Reading Zig API docs for %{label}",
    )

    shard = ctx.actions.declare_file(stem + ".ir.pb")
    extract = ctx.actions.args()
    extract.add("zig_extract")
    extract.add("--dump", dump)
    extract.add("--sources", manifest)
    extract.add("--package", package)
    if config:
        extract.add("--config", config)
    extract.add("--out", shard)
    ctx.actions.run(
        executable = extract_tool,
        arguments = [extract],
        inputs = [dump, manifest],
        outputs = [shard],
        mnemonic = "DxDocsZigExtract",
        toolchain = None,
        progress_message = "Extracting Zig API docs for %{label}",
    )
    return struct(shard = shard, dump = dump, srcs_manifest = manifest)

def _zig_doc_shard_impl(ctx):
    lib = ctx.attr.lib
    own = direct_srcs(lib, ["zig"])
    if not own:
        fail("zig_doc_shard " + str(ctx.label) + ": lib lists no .zig srcs")
    package = ctx.attr.package or lib.label.name
    action = zig_shard_action(ctx, own, package, ctx.attr.config, ctx.label.name, ctx.executable._dump, ctx.executable._extract)
    return [
        DefaultInfo(files = depset([action.shard])),
        OutputGroupInfo(
            dump = depset([action.dump]),
            srcs_manifest = depset([action.srcs_manifest]),
        ),
        DocsShardInfo(language = "zig", package = package, shard = action.shard),
    ]

zig_doc_shard = rule(
    doc = "Converts one Zig library's public API into a DocIr shard with the pinned Zig's std.zig.Ast.",
    implementation = _zig_doc_shard_impl,
    attrs = {
        "config": attr.string(doc = "Extra configuration identity recorded on every symbol."),
        "lib": attr.label(
            mandatory = True,
            providers = [ZigModuleInfo],
            aspects = [direct_srcs_aspect],
            doc = "The zig_library to document.",
        ),
        "package": attr.string(doc = "Package segment of the symbol ids. Defaults to the lib name."),
        "_dump": attr.label(
            cfg = "exec",
            default = Label("//tools/docs/zig/dump:zig_doc_dump"),
            executable = True,
        ),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:zig_extract"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)
