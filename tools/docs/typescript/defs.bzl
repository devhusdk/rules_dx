"""TypeScript API reference shards built from the pinned TypeDoc JSON."""

load("@aspect_rules_js//js:defs.bzl", "js_run_binary")
load("@aspect_rules_js//js:libs.bzl", "js_lib_helpers")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")
load(":shard.bzl", "TYPEDOC_JSON_SCHEMA", "typedoc_arguments", "typedoc_inputs_file", "typescript_shard_action")

visibility(["//..."])

_TYPEDOC = Label("//javascript/private/quality/bin:typedoc_tool")

_RESERVED_OPTIONS = ["plugin", "options", "tsconfig", "entryPoints", "json", "out", "basePath", "disableGit", "sourceLinkTemplate"]

def _docs_typescript_shard_impl(ctx):
    shard = typescript_shard_action(ctx, ctx.file.json, ctx.attr.package, ctx.attr.source_prefix, ctx.attr.config, ctx.label.name, ctx.executable._extract)
    return [
        DefaultInfo(files = depset([shard])),
        DocsShardInfo(language = "typescript", package = ctx.attr.package, shard = shard),
    ]

docs_typescript_shard = rule(
    doc = "Converts one TypeScript project's TypeDoc JSON into a DocIr shard with dx typescript_extract.",
    implementation = _docs_typescript_shard_impl,
    attrs = {
        "config": attr.string(doc = "Configuration identity recorded on every symbol."),
        "json": attr.label(allow_single_file = True, mandatory = True, doc = "The TypeDoc JSON output."),
        "package": attr.string(mandatory = True, doc = "Package segment of the symbol ids."),
        "source_prefix": attr.string(doc = "Repo-relative directory of the TypeScript project."),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:typescript_extract"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)

def _typedoc_inputs_impl(ctx):
    inputs = depset(ctx.files.srcs, transitive = [js_lib_helpers.gather_files_from_js_infos(
        targets = ctx.attr.srcs,
        include_sources = True,
        include_types = False,
        include_transitive_sources = True,
        include_transitive_types = False,
        include_npm_sources = False,
    )])
    return [DefaultInfo(files = depset([typedoc_inputs_file(ctx, ctx.label.name + ".txt", inputs)]))]

typedoc_inputs = rule(
    doc = "Lists the files that a TypeDoc run may see.",
    implementation = _typedoc_inputs_impl,
    attrs = {"srcs": attr.label_list(allow_files = True, doc = "The declared inputs.")},
)

def _check_options(where, options):
    for option in options:
        if not option.startswith("--"):
            continue
        flag = option[2:].split("=", 1)[0]
        if flag in _RESERVED_OPTIONS:
            fail(where + ": option '" + option + "' is set by the rule and cannot be overridden")

def typescript_doc_shard(name, srcs, tsconfig, entry_points, package, deps = [], options = [], **kwargs):
    """Declares a TypeDoc JSON run over one TypeScript project and its DocIr shard."""
    where = "typescript_doc_shard " + native.package_name() + ":" + name
    if len(entry_points) == 0:
        fail(where + ": need at least one entry point")
    if package == "":
        fail(where + ": package is required")
    _check_options(where, options)
    inputs = srcs + [tsconfig] + deps
    typedoc_inputs(
        name = name + "_typedoc_inputs",
        srcs = inputs,
        tags = kwargs.get("tags", []),
    )
    depth = len(native.package_name().split("/")) if native.package_name() else 0

    # Why: js_run_binary runs an external repository's target in external/<repo>/<package>.
    if native.repo_name():
        depth += 2
    root = "/".join([".."] * depth) or "."
    arguments = typedoc_arguments(tsconfig, package, name + ".typedoc.json", entry_points, options, name + "_typedoc_inputs.txt", root)
    js_run_binary(
        name = name + "_typedoc",
        srcs = inputs + [":" + name + "_typedoc_inputs"],
        args = arguments,
        chdir = native.package_name(),
        mnemonic = "DxTypedoc",
        resource_set = "mem_2g",
        outs = [name + ".typedoc.json"],
        tags = kwargs.get("tags", []),
        tool = _TYPEDOC,
        visibility = kwargs.get("visibility"),
    )
    docs_typescript_shard(
        name = name,
        json = ":" + name + ".typedoc.json",
        package = package,
        source_prefix = native.package_name(),
        config = "tsconfig=" + tsconfig + ";entry=" + ",".join(entry_points) + ";typedoc-json=" + TYPEDOC_JSON_SCHEMA + ";options=" + " ".join(options),
        **kwargs,
    )
