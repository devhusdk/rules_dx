"""Avro schema reference shards read from the `doc` attribute of the schemas."""

load("//avro/private:providers.bzl", "AvroInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:quality_tool.bzl", "quality_tool_executable")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "extract_shard_action")

visibility(["//..."])

def avro_shard_action(ctx, srcs, imports, avro_tools, package, stem, extract_tool):
    """Runs avro-tools on each .avdl and the extractor over every schema of one avro_library."""
    if not srcs:
        fail("avro_doc_shard " + str(ctx.label) + ": avro_library lists no schema srcs")
    flags = [("--package", package)]
    inputs = []
    for src in sorted(srcs, key = lambda f: f.path):
        source = repo_relative_path(src.short_path)
        if not src.is_source:
            flags.append(("--generated", source))
        if src.extension == "avdl":
            tree = ctx.actions.declare_directory("%s.%s.schemata" % (stem, src.basename))
            args = ctx.actions.args()
            args.add_all(["idl2schemata", src, tree.path])
            ctx.actions.run(
                executable = avro_tools,
                arguments = [args],
                inputs = depset([src], transitive = [imports]),
                outputs = [tree],
                mnemonic = "DxDocsAvroIdl",
                toolchain = None,
                progress_message = "Reading Avro IDL docs of " + src.short_path,
            )
            inputs.append(tree)
            flags.append(("--schema-dir", "%s=%s" % (tree.path, source)))
        else:
            inputs.append(src)
            flags.append(("--schema", "%s=%s" % (src.path, source)))
    shard = extract_shard_action(ctx, extract_tool, stem, "avro_extract", "Avro", flags, inputs)
    return struct(shard = shard)

def _avro_doc_shard_impl(ctx):
    info = ctx.attr.avro[AvroInfo]
    package = ctx.attr.package or ctx.attr.avro.label.name
    action = avro_shard_action(
        ctx,
        info.direct_srcs,
        info.transitive_srcs,
        quality_tool_executable(ctx.attr._avro_tools, "avro"),
        package,
        ctx.label.name,
        ctx.executable._extract,
    )
    return [
        DefaultInfo(files = depset([action.shard])),
        DocsShardInfo(language = "avro", package = package, shard = action.shard),
    ]

avro_doc_shard = rule(
    doc = "Converts one avro_library's records, enums, fixed types and protocol messages into a DocIr shard.",
    implementation = _avro_doc_shard_impl,
    attrs = {
        "avro": attr.label(
            mandatory = True,
            providers = [AvroInfo],
            doc = "The documented avro_library; its own schemas are documented.",
        ),
        "package": attr.string(doc = "Package segment of the symbol ids; defaults to the name of avro."),
        "_avro_tools": attr.label(default = Label("//config:tool_avro")),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:avro_extract"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)
