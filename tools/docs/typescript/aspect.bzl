"""TypeScript documentation shard aspect."""

load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DocsShardInfo", "docs_rule", "docs_shard_groups")
load("//tools/docs/typescript:shard.bzl", "JS_DOCS_TOOLCHAINS", "TYPEDOC_DOCS_ATTRS", "TYPEDOC_TOOL_ATTRS", "js_docs_entry_points", "js_docs_tsconfig", "typedoc_shard")

visibility(["//core/quality/testdata", "//typescript/private"])

TYPESCRIPT_DOCS_ATTRS = TYPEDOC_DOCS_ATTRS

_TS_ENTRY_EXTENSIONS = ["ts", "tsx", "mts", "cts"]

_TypescriptProjectInfo = provider(
    doc = "The ts_project behind a TypeScript library.",
    fields = {
        "inputs": "depset[File]: what its tsc action reads.",
        "srcs": "List[File]: its direct srcs.",
        "tsconfig": "File: its tsconfig.",
    },
)

def _typescript_project_impl(target, ctx):
    attrs = ctx.rule.attr
    if hasattr(attrs, "tsc") and hasattr(attrs, "_options") and hasattr(attrs, "tsconfig"):
        if OutputGroupInfo not in target or not hasattr(target[OutputGroupInfo], "_action_inputs"):
            return []
        return [_TypescriptProjectInfo(inputs = target[OutputGroupInfo]._action_inputs, srcs = ctx.rule.files.srcs, tsconfig = ctx.rule.file.tsconfig)]
    upstream = getattr(attrs, "upstream", None)
    if type(upstream) == "Target" and _TypescriptProjectInfo in upstream:
        return [upstream[_TypescriptProjectInfo]]
    return []

_typescript_project_aspect = aspect(
    implementation = _typescript_project_impl,
    doc = "Finds the ts_project behind the public name of a TypeScript library.",
    attr_aspects = ["upstream"],
)

def _real_typescript_docs_aspect_impl(target, ctx):
    if DocsShardInfo in target or _TypescriptProjectInfo not in target:
        return []
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return []
    project = target[_TypescriptProjectInfo]
    entry_points = js_docs_entry_points(ctx, project.srcs, _TS_ENTRY_EXTENSIONS)
    if not entry_points:
        return []
    docs = typedoc_shard(ctx, js_docs_tsconfig(ctx, [project.tsconfig]), entry_points, project.inputs)
    return docs_shard_groups(ctx, docs.shard, groups = docs.groups)

real_typescript_docs_aspect = aspect(
    implementation = _real_typescript_docs_aspect_impl,
    doc = "Puts the TypeScript docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("javascript"),
    attrs = TYPEDOC_TOOL_ATTRS,
    fragments = ["cpp"],
    requires = [_typescript_project_aspect],
    toolchains = JS_DOCS_TOOLCHAINS,
)

typescript_library_docs = docs_rule(real_typescript_docs_aspect)
