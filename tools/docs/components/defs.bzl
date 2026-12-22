"""Component API reference shards built from the pinned component metadata tools."""

load("@aspect_rules_js//js:defs.bzl", "js_run_binary")
load("//tools/docs/components:shard.bzl", "COMPONENT_LANGUAGES", "component_config", "component_shard_action")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo")

visibility(["//..."])

def _component_doc_shard_impl(ctx):
    shard = component_shard_action(ctx, ctx.executable._extract, ctx.label.name, ctx.file.meta, ctx.attr.language, ctx.attr.package, ctx.attr.source_prefix, ctx.attr.config)
    return [
        DefaultInfo(files = depset([shard])),
        DocsShardInfo(language = ctx.attr.language, package = ctx.attr.package, shard = shard),
    ]

component_doc_shard = rule(
    doc = "Converts one project's dx-component-meta/1 JSON into a DocIr shard.",
    implementation = _component_doc_shard_impl,
    attrs = {
        "config": attr.string(doc = "Configuration identity recorded on every symbol."),
        "language": attr.string(mandatory = True, doc = "Language segment of the symbol ids; must equal the metadata framework."),
        "meta": attr.label(allow_single_file = True, mandatory = True, doc = "The dx-component-meta/1 JSON."),
        "package": attr.string(mandatory = True, doc = "Package segment of the symbol ids."),
        "source_prefix": attr.string(doc = "Repo-relative directory of the project."),
        "_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:component_extract"),
            executable = True,
        ),
    },
    provides = [DocsShardInfo],
)

def _project_shard(language, name, srcs, tsconfig, entry_points, package, node_modules, package_json, deps, kwargs):
    where = language + "_doc_shard " + native.package_name() + ":" + name
    if len(entry_points) == 0:
        fail(where + ": need at least one entry point")
    if package == "":
        fail(where + ": package is required")
    spec = COMPONENT_LANGUAGES[language]
    meta = name + ".component_meta.json"
    arguments = ["--tsconfig", tsconfig, "--out", meta]
    for entry in entry_points:
        arguments.extend(["--entry", entry])
    js_run_binary(
        name = name + "_meta",
        srcs = srcs + [tsconfig] + ([package_json] if package_json else []) + deps + ([node_modules + "/" + spec.framework] if spec.framework else []),
        args = arguments,
        chdir = native.package_name(),
        mnemonic = spec.mnemonic,
        resource_set = "mem_2g",
        outs = [meta],
        tags = kwargs.get("tags", []),
        tool = Label("//javascript/private/quality/bin:" + language + "_component_meta_tool"),
        visibility = kwargs.get("visibility"),
    )
    component_doc_shard(
        name = name,
        meta = ":" + meta,
        language = language,
        package = package,
        source_prefix = native.package_name(),
        config = component_config(language, tsconfig, entry_points),
        **kwargs,
    )

def vue_doc_shard(name, srcs, tsconfig, entry_points, package, node_modules, package_json = None, deps = [], **kwargs):
    """Declares a component metadata run over one Vue project and its DocIr shard."""
    _project_shard("vue", name, srcs, tsconfig, entry_points, package, node_modules, package_json, deps, kwargs)

def svelte_doc_shard(name, srcs, tsconfig, entry_points, package, node_modules, package_json = None, deps = [], **kwargs):
    """Declares a component metadata run over one Svelte project and its DocIr shard."""
    _project_shard("svelte", name, srcs, tsconfig, entry_points, package, node_modules, package_json, deps, kwargs)

def astro_doc_shard(name, srcs, tsconfig, entry_points, package, node_modules, package_json = None, deps = [], **kwargs):
    """Declares a component metadata run over one Astro project and its DocIr shard."""
    _project_shard("astro", name, srcs, tsconfig, entry_points, package, node_modules, package_json, deps, kwargs)

def mdx_doc_shard(name, srcs, tsconfig, entry_points, package, deps = [], **kwargs):
    """Declares a component metadata run over one MDX project and its DocIr shard."""
    _project_shard("mdx", name, srcs, tsconfig, entry_points, package, None, None, deps, kwargs)
