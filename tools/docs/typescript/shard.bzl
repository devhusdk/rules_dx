"""TypeScript DocIr shard action shared by the rule and the docs aspect."""

load("//tools/docs/ir:shard.bzl", "extract_shard_action")

visibility(["//tools/docs/javascript"])

TYPEDOC_JSON_SCHEMA = "2.0"

def _declared_path(file):
    path = file.path[len(file.root.path) + 1:] if file.root.path else file.path
    return None if "node_modules" in path.split("/") else path

def typedoc_inputs_file(ctx, name, inputs):
    """Writes the paths under the output root of the inputs TypeDoc may see, npm packages left out."""
    file = ctx.actions.declare_file(name)
    paths = ctx.actions.args()
    paths.set_param_file_format("multiline")
    paths.add_all(inputs, map_each = _declared_path, expand_directories = False)
    ctx.actions.write(file, paths)
    return file

def typedoc_arguments(tsconfig, package, json, entry_points, options, inputs_file, root = ".", base_path = "."):
    """Returns the launcher's command line for one project: the inputs file, the output root it is relative to, then TypeDoc's own arguments."""
    arguments = [
        inputs_file,
        root,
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
