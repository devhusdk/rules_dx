"""Kubernetes real quality aspects."""

load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load("//core/quality:real_core.bzl", "real_config", "real_config_targets", "real_context", "real_make_aspect", "real_member", "real_tools_of_classes")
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

def _chart_context(target, ctx, tool, inputs = [], options = {}, notes = []):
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
        notes = notes,
    )

def _helm_hook(target, ctx, resolved, _capability, what, _shared):
    if HelmChartInfo not in target:
        return without(resolved, "helm", _NO_CHART)
    if not _has_schemas(target, ctx, "helm", what):
        paths = [path for stage in resolved if stage["tool"] == "helm" for path in stage["sources"]]
        return _chart_context(target, ctx, "helm", notes = ["kubeconform on " + " ".join(paths) + ": skipped, " + _NO_SCHEMAS])
    kubeconform = quality_tool_single_file(ctx.attr._kubeconform, "kubeconform")
    return _chart_context(target, ctx, "helm", [kubeconform], {"path_tools": [("kubeconform", kubeconform)]})

def _kubeconform_hook(target, ctx, resolved, _capability, what, _shared):
    return real_context() if _has_schemas(target, ctx, "kubeconform", what) else without(resolved, "kubeconform", _NO_SCHEMAS)

def _trivy_hook(target, ctx, _resolved, _capability, _what, _shared):
    if HelmChartInfo not in target:
        return real_context()
    return _chart_context(target, ctx, "trivy")

HOOK_ORDER = ["helm", "kubeconform", "trivy_config"]

HOOKS = {"helm": _helm_hook, "kubeconform": _kubeconform_hook, "trivy_config": _trivy_hook}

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
