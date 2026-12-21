"""Kubernetes real quality aspects."""

load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")
load("//helm/private:providers.bzl", "HelmChartInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "helm": {
        "config": real_config_flag("//config:config_kubeconform"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "kubernetes",
    },
    "kubeconform": {
        "config": real_config_flag("//config:config_kubeconform"),
        "engine": "split",
        "kind": "file",
        "reads_sources": True,
        "resources": "light",
        "shard": "kubernetes",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["helm", "kubernetes"],
        "config": real_config_flag("//config:config_trivy_config"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "kubernetes",
    },
}

SHARD_SPECS = {
    "real_kubernetes_lint": {
        "capability": "lint",
        "doc": "Additive Kubernetes lint family aspect (kubeconform, helm).",
        "shard": "kubernetes",
    },
}

def _chart_context(target, ctx, what, tool, inputs = [], options = {}):
    """Stages the chart context file and the vendored subcharts of one helm_library target for a tool."""
    if HelmChartInfo not in target:
        fail(what + ": helm needs a helm_library target")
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
    return real_context(
        tool_files = tool_files,
        inputs = staged + inputs,
        resolve_pairs = [(f.short_path, f, False) for f in chart.subcharts],
        options = options,
    )

def _helm_hook(target, ctx, _resolved, _capability, what, _shared):
    kubeconform = quality_tool_single_file(ctx.attr._kubeconform, "kubeconform")
    return _chart_context(target, ctx, what, "helm", [kubeconform], {"path_tools": [("kubeconform", kubeconform)]})

def _trivy_hook(target, ctx, _resolved, _capability, what, _shared):
    if HelmChartInfo not in target:
        return real_context()
    return _chart_context(target, ctx, what, "trivy")

HOOK_ORDER = ["helm", "trivy_config"]

HOOKS = {"helm": _helm_hook, "trivy_config": _trivy_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_kubernetes_lint_aspect = real_make_aspect(_CFG, "real_kubernetes_lint")
