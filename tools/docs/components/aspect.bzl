"""Vue, Svelte, Astro and MDX documentation shard aspect."""

load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/components:shard.bzl", "COMPONENT_LANGUAGES", "component_config", "component_shard_action")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "docs_option", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/javascript:tsconfig.bzl", "js_docs_tsconfig_aspect", "js_docs_tsconfigs")
load("//tools/docs/typescript:shard.bzl", "JS_DOCS_ATTRS", "JS_DOCS_TOOLCHAINS", "js_docs_directory", "js_docs_entry_points", "js_docs_inputs", "js_docs_tsconfig")

visibility(["//core/quality/testdata", "//javascript/private"])

COMPONENTS_DOCS_ATTRS = JS_DOCS_ATTRS

def _component_language(ctx):
    if docs_option(ctx, "entry_points", None):
        paths = docs_option(ctx, "entry_points", None)
    else:
        paths = [f.basename for f in getattr(ctx.rule.files, "srcs", [])]
    for language, spec in COMPONENT_LANGUAGES.items():
        if paths and all([path.endswith("." + spec.extension) for path in paths]):
            return language
    return None

def _component_shard(target, ctx, language):
    entry_points = js_docs_entry_points(ctx, getattr(ctx.rule.files, "srcs", []), [COMPONENT_LANGUAGES[language].extension])
    tsconfig_file = js_docs_tsconfig(ctx, js_docs_tsconfigs(target))
    if not entry_points or not tsconfig_file:
        return []
    js = target[_JsInfo]
    package = ctx.label.package
    stem = "_dx_docs/" + ctx.label.name
    meta = ctx.actions.declare_file(stem + ".component_meta.json")
    tsconfig = repo_relative_path(tsconfig_file.short_path)
    if package:
        prefix = package + "/"
        tsconfig = tsconfig.removeprefix(prefix) if tsconfig.startswith(prefix) else "../" * len(package.split("/")) + tsconfig
    args = ctx.actions.args()
    args.add("--bazel-bindir", ctx.bin_dir.path)
    args.add("--tsconfig", tsconfig)
    args.add("--out", stem + ".component_meta.json")
    args.add_all(entry_points, before_each = "--entry")
    ctx.actions.run(
        executable = helper_target(getattr(ctx.attr, "_" + language + "_meta")).files_to_run,
        arguments = [args],
        inputs = js_docs_inputs(ctx, depset(transitive = [js.transitive_sources, js.npm_sources])),
        outputs = [meta],
        mnemonic = COMPONENT_LANGUAGES[language].mnemonic,
        progress_message = "Reading component metadata of %{label}",
        env = {"JS_BINARY__CHDIR": js_docs_directory(ctx), "JS_BINARY__PATCH_NODE_FS": "1"},
        resource_set = _mem_2g,
    )
    shard = component_shard_action(ctx, helper_target(ctx.attr._component_extract).files_to_run, stem, meta, language, docs_package(ctx), package, component_config(language, tsconfig, entry_points))
    return docs_shard_groups(ctx, shard, groups = {"component_meta_json": depset([meta])})

def _mem_2g(_os, _inputs):
    return {"memory": 2048}

def _real_components_docs_aspect_impl(target, ctx):
    if _JsInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    language = _component_language(ctx)
    return _component_shard(target, ctx, language) if language else []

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
    toolchains = JS_DOCS_TOOLCHAINS,
)

components_library_docs = docs_rule(real_components_docs_aspect)
