"""TypeScript documentation shard aspect."""

load("@aspect_rules_js//js:libs.bzl", "js_binary_lib")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/typescript:shard.bzl", "TYPEDOC_JSON_SCHEMA", "typedoc_arguments", "typedoc_inputs_file", "typescript_shard_action")

visibility(["//core/quality/testdata", "//typescript/private"])

TYPESCRIPT_DOCS_ATTRS = DOCS_ATTRS

_TS_ENTRY_EXTENSIONS = ["ts", "tsx", "mts", "cts"]

_TS_TEST_MARKERS = [".test.", ".spec.", "_test."]

def _typescript_entry_point(file):
    name = file.basename
    if file.extension not in _TS_ENTRY_EXTENSIONS or ".d." in name:
        return False
    return not any([marker in name for marker in _TS_TEST_MARKERS])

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

def _typescript_docs_shard(target, ctx):
    if DocsShardInfo in target or _TypescriptProjectInfo not in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    project = target[_TypescriptProjectInfo]
    entry_points = sorted([repo_relative_path(f.short_path) for f in project.srcs if _typescript_entry_point(f)])
    if not entry_points:
        return None
    package = docs_package(ctx)
    tsconfig = repo_relative_path(project.tsconfig.short_path)
    stem = "_dx_docs/" + ctx.label.name
    typedoc_json = ctx.actions.declare_file(stem + ".typedoc.json")
    inputs = project.inputs
    inputs_file = typedoc_inputs_file(ctx, stem + ".typedoc_inputs.txt", inputs)
    arguments = ctx.actions.args()
    arguments.add_all(typedoc_arguments(tsconfig, package, typedoc_json.path[len(ctx.bin_dir.path) + 1:], entry_points, [], inputs_file.path[len(ctx.bin_dir.path) + 1:], base_path = ctx.label.package or "."))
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
    return typescript_shard_action(ctx, typedoc_json, package, ctx.label.package, config, stem, ctx.executable._ts_extract)

def _real_typescript_docs_aspect_impl(target, ctx):
    return docs_shard_groups(ctx, _typescript_docs_shard(target, ctx))

real_typescript_docs_aspect = aspect(
    implementation = _real_typescript_docs_aspect_impl,
    doc = "Puts the TypeScript docs shard of a target in dx_results and dx_docs_shards.",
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
    requires = [_typescript_project_aspect],
)

typescript_library_docs = docs_rule(real_typescript_docs_aspect)
