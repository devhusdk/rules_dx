"""Vue, Svelte, Astro and MDX documentation shard aspect."""

load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/components:shard.bzl", "COMPONENT_LANGUAGES", "component_config", "component_shard_action")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/javascript:tsconfig.bzl", "js_docs_tsconfig_aspect", "js_docs_tsconfigs")

visibility(["//core/quality/testdata", "//javascript/private"])

COMPONENTS_DOCS_ATTRS = DOCS_ATTRS

def _component_docs_shard(target, ctx):
    if _JsInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    srcs = sorted(getattr(ctx.rule.files, "srcs", []), key = lambda f: f.path)
    for language, spec in COMPONENT_LANGUAGES.items():
        if srcs and all([f.extension == spec.extension for f in srcs]):
            return _component_shard(target[_JsInfo], js_docs_tsconfigs(target), ctx, language, srcs)
    return None

def _component_shard(js, tsconfigs, ctx, language, srcs):
    inputs = depset(transitive = [js.transitive_sources, js.npm_sources])
    package = ctx.label.package
    if len(tsconfigs) != 1:
        return None
    stem = "_dx_docs/" + ctx.label.name
    meta = ctx.actions.declare_file(stem + ".component_meta.json")
    entry_points = [f.short_path[len(package) + 1:] if package else f.short_path for f in srcs]
    tsconfig = tsconfigs[0].basename
    args = ctx.actions.args()
    args.add("--bazel-bindir", ctx.bin_dir.path)
    args.add("--tsconfig", tsconfig)
    args.add("--out", stem + ".component_meta.json")
    for entry in entry_points:
        args.add("--entry", entry)
    ctx.actions.run(
        executable = helper_target(getattr(ctx.attr, "_" + language + "_meta")).files_to_run,
        arguments = [args],
        inputs = inputs,
        outputs = [meta],
        mnemonic = COMPONENT_LANGUAGES[language].mnemonic,
        progress_message = "Reading component metadata of %{label}",
        env = {"JS_BINARY__CHDIR": package, "JS_BINARY__PATCH_NODE_FS": "1"},
        resource_set = _mem_2g,
    )
    return component_shard_action(ctx, helper_target(ctx.attr._component_extract).files_to_run, stem, meta, language, docs_package(ctx), package, component_config(language, tsconfig, entry_points))

def _mem_2g(_os, _inputs):
    return {"memory": 2048}

def _real_components_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _component_docs_shard(target, ctx))

real_components_docs_aspect = aspect(
    implementation = _real_components_docs_aspect_impl,
    doc = "Puts the Vue, Svelte, Astro and MDX docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("javascript"),
    attrs = {
        "_astro_meta": helper_attr("astro_component_meta"),
        "_component_extract": helper_attr("component_extract"),
        "_mdx_meta": helper_attr("mdx_component_meta"),
        "_svelte_meta": helper_attr("svelte_component_meta"),
        "_vue_meta": helper_attr("vue_component_meta"),
    },
    fragments = ["cpp"],
    requires = [js_docs_tsconfig_aspect],
)

components_library_docs = docs_rule(real_components_docs_aspect)
