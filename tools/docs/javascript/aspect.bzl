"""JavaScript documentation shard aspect."""

load("@aspect_rules_js//js:libs.bzl", "js_binary_lib")
load("@aspect_rules_js//js:providers.bzl", _JsInfo = "JsInfo")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/javascript:tsconfig.bzl", "js_docs_tsconfig_aspect", "js_docs_tsconfigs")
load("//tools/docs/typescript:shard.bzl", "TYPEDOC_JSON_SCHEMA", "typedoc_arguments", "typedoc_inputs_file", "typescript_shard_action")

visibility(["//core/quality/testdata", "//javascript/private"])

JAVASCRIPT_DOCS_ATTRS = DOCS_ATTRS

_TS_TEST_MARKERS = [".test.", ".spec.", "_test."]

_JS_ENTRY_EXTENSIONS = ["js", "mjs", "cjs", "jsx"]

def _javascript_docs_shard(target, ctx):
    if _JsInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    srcs = sorted(getattr(ctx.rule.files, "srcs", []), key = lambda f: f.path)
    if not srcs or not all([f.extension in _JS_ENTRY_EXTENSIONS for f in srcs]):
        return None
    js = target[_JsInfo]
    package = ctx.label.package
    tsconfigs = js_docs_tsconfigs(target)
    if len(tsconfigs) != 1:
        return None
    entry_points = sorted([repo_relative_path(f.short_path) for f in srcs if not any([marker in f.basename for marker in _TS_TEST_MARKERS])])
    if not entry_points:
        return None
    tsconfig = repo_relative_path(tsconfigs[0].short_path)
    stem = "_dx_docs/" + ctx.label.name
    typedoc_json = ctx.actions.declare_file(stem + ".typedoc.json")
    inputs = depset(transitive = [js.transitive_sources, js.npm_sources])
    inputs_file = typedoc_inputs_file(ctx, stem + ".typedoc_inputs.txt", inputs)
    arguments = ctx.actions.args()
    arguments.add_all(typedoc_arguments(tsconfig, docs_package(ctx), typedoc_json.path[len(ctx.bin_dir.path) + 1:], entry_points, [], inputs_file.path[len(ctx.bin_dir.path) + 1:], base_path = package or "."))
    js_binary_lib.run_binary_action(
        ctx,
        mnemonic = "DxTypedoc",
        progress_message = "TypeDoc JSON of %{label}",
        executable = ctx.attr._typedoc[DefaultInfo].files_to_run,
        inputs = depset([inputs_file], transitive = [inputs]),
        outputs = [typedoc_json],
        arguments = [arguments],
        resource_set = dx_heavy_resources,
    )
    config = "tsconfig=" + tsconfig + ";entry=" + ",".join(entry_points) + ";typedoc-json=" + TYPEDOC_JSON_SCHEMA + ";options="
    return typescript_shard_action(ctx, typedoc_json, docs_package(ctx), package, config, stem, ctx.executable._ts_extract)

def _real_javascript_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _javascript_docs_shard(target, ctx))

real_javascript_docs_aspect = aspect(
    implementation = _real_javascript_docs_aspect_impl,
    doc = "Puts the JavaScript docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("javascript"),
    attrs = {
        "_ts_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:typescript_extract"),
            executable = True,
        ),
        "_typedoc": attr.label(
            cfg = "exec",
            default = Label("//javascript/private/quality/bin:typedoc"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
    requires = [js_docs_tsconfig_aspect],
)

javascript_library_docs = docs_rule(real_javascript_docs_aspect)
