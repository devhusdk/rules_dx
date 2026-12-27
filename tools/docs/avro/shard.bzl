"""Avro schema reference shards read from the `doc` attribute of the schemas."""

load("//core:rlocation.bzl", "repo_relative_path")
load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility("private")

def avro_shard_action(ctx, srcs, imports, avro_tools, package, stem, extract_tool):
    """Runs avro-tools on each .avdl and the extractor over every schema of one avro_library."""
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
    return extract_shard_action(ctx, extract_tool, stem, "avro_extract", "Avro", flags, inputs)
