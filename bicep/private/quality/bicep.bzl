"""Bicep real quality aspects."""

load("//bicep/private:providers.bzl", "BicepInfo")
load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "bicep": {
        "config": real_config_flag("//config:config_bicep"),
        "engine": "split",
        "kind": "file",
        "resources": "medium",
        "shard": "bicep",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["bicep"],
        "config": real_config_flag("//config:config_trivy_config"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "bicep",
    },
}

SHARD_SPECS = {
    "real_bicep_format": {
        "capability": "format",
        "doc": "Additive Bicep format family aspect (bicep format).",
        "shard": "bicep",
    },
    "real_bicep_lint": {
        "capability": "lint",
        "doc": "Additive Bicep lint family aspect (bicep lint).",
        "shard": "bicep",
    },
}

def _module_context(target, inputs = [], options = {}):
    """Stages the restored registry modules and resolves the source and data closure of one bicep_library."""
    info = target[BicepInfo]
    tool_files = []
    staged = []
    for f in info.transitive_registry.to_list():
        rel = f.short_path.partition("/home/.bicep/")[2]
        if rel:
            stage(tool_files, staged, "dx-bicep/home/.bicep/" + rel, f)
    closure = depset(transitive = [info.transitive_srcs, info.transitive_data])
    return real_context(tool_files = tool_files, inputs = staged + inputs, resolve_lists = [real_resolve_list(closure)], options = options)

def _bicep_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if BicepInfo not in target:
        return real_context()
    return _module_context(target)

def _trivy_hook(target, ctx, _resolved, _capability, _what, _shared):
    if BicepInfo not in target:
        return real_context()
    bicep = quality_tool_single_file(ctx.attr._bicep, "bicep")
    return _module_context(target, [bicep], {"path_tools": [("bicep", bicep)]})

HOOK_ORDER = ["bicep", "trivy_config"]

HOOKS = {
    "bicep": _bicep_hook,
    "trivy_config": _trivy_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_bicep_format_aspect = real_make_aspect(_CFG, "real_bicep_format")

real_bicep_lint_aspect = real_make_aspect(_CFG, "real_bicep_lint")
