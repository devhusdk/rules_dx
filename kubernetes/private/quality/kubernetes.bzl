"""Kubernetes real quality aspects."""

load("@bazel_skylib//lib:paths.bzl", "paths")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:pipeline.bzl", "restrict_pipeline_classes", "stage_sources")
load("//core/quality:quality_tool.bzl", "helper_target", "quality_tool_single_file")
load("//core/quality:real_core.bzl", "real_config", "real_config_targets", "real_context", "real_make_aspect", "real_member")
load("//helm/private:providers.bzl", "HelmChartInfo")

visibility(["//core/quality/testdata", "//helm/private", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "helm": {
        "kind": "file",
        "resources": "light",
    },
    "kubeconform": {
        "kind": "file",
        "resources": "light",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["helm", "kubernetes"],
        "kind": "file",
        "resources": "light",
    },
}

_NO_SCHEMAS = "no Kubernetes schemas are set. Declare kubernetes_schemas(name = \"kubernetes_schemas\", kubernetes_version = \"1.32.0\", schemas = [...]) from @rules_dx//kubernetes:defs.bzl and add aspect_hints = [\":kubernetes_schemas\"], or tag the target no-lint"

_NO_CHART = "the target is no chart. Own the files with helm_library from @rules_dx//helm:defs.bzl, or tag the target no-lint"

def _has_schemas(target, ctx, tool, what):
    return "kubeconform" in real_config_targets(target, ctx, [tool], what)

def _chart_context(target, ctx, tool, inputs = [], options = {}, note_files = []):
    """Stages the chart context file and the vendored subcharts of one helm_library target for a tool."""
    chart = target[HelmChartInfo]
    context = ctx.actions.declare_file(target.label.name + "-" + tool + "-context.json")
    ctx.actions.write(
        output = context,
        content = json.encode({
            "chart_root": chart.chart_root,
            "namespace": chart.namespace,
            "release": chart.release_name,
            "schema_version": 1,
            "values": [f.short_path for f in chart.values],
        }),
    )
    tool_files = []
    staged = []
    stage(tool_files, staged, "dx-helm/context.json", context)
    for subchart in chart.subcharts:
        stage(tool_files, staged, subchart.short_path, subchart)
    return real_context(
        tool_files = tool_files,
        inputs = staged + inputs,
        options = options,
        note_files = note_files,
    )

def _rendered_chart_note(target, ctx, note, shared):
    """Returns a file that holds the note, or nothing when Chart.yaml says that the chart is a library, which helm does not render."""
    chart = shared.path_to_file[paths.join(target[HelmChartInfo].chart_root, "Chart.yaml")]
    text = ctx.actions.declare_file(target.label.name + "-kubeconform-note.txt")
    ctx.actions.write(text, note + "\n")
    out = ctx.actions.declare_file(target.label.name + "-kubeconform-skips.txt")
    ctx.actions.run(
        executable = helper_target(ctx.attr._quality_plan).files_to_run,
        inputs = [chart, text],
        outputs = [out],
        arguments = ["quality_plan", "--rendered-chart-note", chart.path, text.path, out.path],
        mnemonic = "DxQualityChartNote",
        progress_message = "Dx quality chart note %{label}",
    )
    return out

def _helm_hook(target, ctx, resolved, _capability, what, shared):
    if HelmChartInfo not in target:
        return without(resolved, "helm", _NO_CHART)
    if not _has_schemas(target, ctx, "helm", what):
        files = [path for stage in resolved if stage["tool"] == "helm" for path in stage["sources"]]
        note = "kubeconform on " + " ".join(files) + ": skipped, " + _NO_SCHEMAS
        return _chart_context(target, ctx, "helm", note_files = [_rendered_chart_note(target, ctx, note, shared)])
    kubeconform = quality_tool_single_file(ctx.attr._helm_kubeconform, "kubeconform")
    return _chart_context(target, ctx, "helm", [kubeconform], {"path_tools": [("kubeconform", kubeconform)]})

def _kubeconform_hook(target, ctx, resolved, _capability, what, _shared):
    return real_context() if _has_schemas(target, ctx, "kubeconform", what) else without(resolved, "kubeconform", _NO_SCHEMAS)

def _trivy_hook(target, ctx, resolved, _capability, _what, shared):
    if HelmChartInfo in target:
        return _chart_context(target, ctx, "trivy")
    sources = {class_id: [f.short_path for f in files] for class_id, files in shared.direct_files.items()}
    templates = stage_sources(sources, ["helm"])
    if not templates:
        return real_context()
    return real_context(
        resolved = restrict_pipeline_classes(resolved, {"trivy_config": ["kubernetes"]}, sources),
        notes = ["trivy_config on " + " ".join(templates) + ": skipped, " + _NO_CHART],
    )

HOOK_ORDER = ["helm", "kubeconform", "trivy_config"]

HOOKS = {"helm": _helm_hook, "kubeconform": _kubeconform_hook, "trivy_config": _trivy_hook}

_LINT_TOOL_ATTRS = {
    "helm": {
        "_helm_kubeconform": attr.label(default = "//config:tool_kubeconform", doc = "The pinned kubeconform that checks the manifests helm renders."),
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = {"real_kubernetes_lint": {"tool_attrs": _LINT_TOOL_ATTRS}},
    shard = "kubernetes",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_kubernetes_lint_aspect = real_make_aspect(_CFG, "real_kubernetes_lint")
