"""TypeScript DocIr shard action shared by the rule and the docs aspect."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility(["//tools/docs/javascript"])

TYPEDOC_JSON_SCHEMA = "2.0"

def typedoc_arguments(tsconfig, package, json, entry_points, options, base_path = "."):
    """Returns the TypeDoc command line for one project."""
    arguments = [
        "--tsconfig",
        tsconfig,
        "--name",
        package,
        "--basePath",
        base_path,
        "--json",
        json,
        "--disableGit",
        "--sourceLinkTemplate",
        "{path}",
        "--excludePrivate",
        "--excludeProtected",
        "--excludeInternal",
        "--excludeExternals",
        "--treatWarningsAsErrors",
        "--treatValidationWarningsAsErrors",
    ]
    for entry in entry_points:
        arguments.extend(["--entryPoints", entry])
    return arguments + options

def typescript_shard_action(ctx, typedoc_json, package, source_prefix, config, stem, extract_tool):
    """Converts one project's TypeDoc JSON into a DocIr shard."""
    flags = [
        ("--typedoc", typedoc_json),
        ("--package", package),
        ("--source-prefix", source_prefix),
        ("--config", config),
    ]
    shard = extract_shard_action(ctx, extract_tool, stem, "typescript_extract", "TypeScript", flags, [typedoc_json])
    return shard
