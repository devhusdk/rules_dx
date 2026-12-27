"""JavaScript documentation shard aspect."""

load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "docs_option", "docs_rule", "docs_shard_groups")
load("//tools/docs/javascript:tsconfig.bzl", "js_docs_tsconfig_aspect", "js_docs_tsconfigs")
load("//tools/docs/typescript:shard.bzl", "JS_DOCS_TOOLCHAINS", "TYPEDOC_DOCS_ATTRS", "TYPEDOC_TOOL_ATTRS", "js_docs_entry_points", "js_docs_tsconfig", "typedoc_shard")

visibility(["//core/quality/testdata", "//javascript/private"])

JAVASCRIPT_DOCS_ATTRS = TYPEDOC_DOCS_ATTRS

_JS_ENTRY_EXTENSIONS = ["js", "mjs", "cjs", "jsx"]

def _real_javascript_docs_aspect_impl(target, ctx):
    if _JsInfo not in target or DocsShardInfo in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    srcs = getattr(ctx.rule.files, "srcs", [])
    chosen = docs_option(ctx, "entry_points", None)
    if chosen and not any([entry.rpartition(".")[2] in _JS_ENTRY_EXTENSIONS for entry in chosen]):
        return []
    if not chosen and not all([f.extension in _JS_ENTRY_EXTENSIONS for f in srcs]):
        return []
    entry_points = js_docs_entry_points(ctx, srcs, _JS_ENTRY_EXTENSIONS)
    tsconfig = js_docs_tsconfig(ctx, js_docs_tsconfigs(target))
    if not entry_points or not tsconfig:
        return []
    js = target[_JsInfo]
    docs = typedoc_shard(ctx, tsconfig, entry_points, depset(transitive = [js.transitive_sources, js.npm_sources]))
    return docs_shard_groups(ctx, docs.shard, groups = docs.groups)

real_javascript_docs_aspect = aspect(
    implementation = _real_javascript_docs_aspect_impl,
    doc = "Puts the JavaScript docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("javascript"),
    attrs = TYPEDOC_TOOL_ATTRS,
    fragments = ["cpp"],
    requires = [js_docs_tsconfig_aspect],
    toolchains = JS_DOCS_TOOLCHAINS,
)

javascript_library_docs = docs_rule(real_javascript_docs_aspect)
