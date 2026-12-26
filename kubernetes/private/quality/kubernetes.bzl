"""Kubernetes real quality aspects."""

load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_tools_of_classes")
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
    for subchart in chart.subcharts:
        stage(tool_files, staged, subchart.short_path, subchart)
    return real_context(
        tool_files = tool_files,
        inputs = staged + inputs,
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

def _config(tools):
    return real_config(
        tools = tools,
        shard = "kubernetes",
        hook_order = [tool for tool in HOOK_ORDER if tool in tools],
        context_hooks = {tool: hook for tool, hook in HOOKS.items() if tool in tools},
    )

_CFG = _config(TOOLS)

MEMBER = real_member(_CFG)

MANIFEST_MEMBER = real_member(_config(real_tools_of_classes(TOOLS, ["kubernetes"])))

real_kubernetes_lint_aspect = real_make_aspect(_CFG, "real_kubernetes_lint")
