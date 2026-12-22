"""Julia real quality aspects."""

load("@rules_julia//julia:julia_info.bzl", "JuliaInfo")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality/testdata", "//julia/tests", "//tools/testing/conformance", "@dx_quality//..."])

_PROJECT = LOCK_REGISTRY["julia"]["manifest"]

TOOLS = {
    "jet": {
        "fallback": "@rules_dx//config:tool_jet_default",
        "kind": "setting",
        "resources": "heavy",
        "shard": "julia",
    },
    "julialint": {
        "config": real_config_flag("//config:config_julialint"),
        "fallback": "@rules_dx//config:tool_julialint_default",
        "kind": "setting",
        "resources": "medium",
        "shard": "julia",
    },
    "julia_format": {
        "kind": "setting",
        "resources": "medium",
        "shard": "julia",
        "target_tool": real_target_tool("julia_library, julia_binary or julia_test", "@rules_dx//julia:defs.bzl", "@rules_dx//config:tool_julia_format_fallback"),
    },
}

SHARD_SPECS = {
    "real_julia_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Julia typecheck family aspect (JET).",
        "shard": "julia",
    },
    "real_julia_format": {
        "capability": "format",
        "doc": "Additive Julia format family aspect (JuliaFormatter).",
        "shard": "julia",
    },
    "real_julia_lint": {
        "capability": "lint",
        "doc": "Additive Julia lint family aspect (JuliaWorkspaces).",
        "shard": "julia",
    },
}

_JET_RF = "dx-jet/rf/"

def jet_source_line(f):
    """Stages one dependency source of a JET target below dx-jet/rf."""
    if f.is_directory:
        return None
    return _JET_RF + runfiles_path("_main", f.short_path) + "\t" + f.path

def jet_project_line(f):
    """Stages a package's Project.toml from the runfiles, leaving out the toolchain's own stdlib projects."""
    if f.basename not in (_PROJECT, "Julia" + _PROJECT) or "/share/julia/" in f.short_path:
        return None
    return jet_source_line(f)

def _jet_roots(target, ctx, path_to_file):
    """Returns the workspace paths of the files JET analyzes from."""
    info = target[JuliaInfo]
    owned = {f.path: ws for (ws, f) in path_to_file.items()}
    main = getattr(ctx.rule.attr, "main", None)
    main_files = main.files.to_list() if main != None else []
    if info.entry != None and info.entry.path in owned:
        return [owned[info.entry.path]]
    if len(main_files) == 1 and main_files[0].path in owned:
        return [owned[main_files[0].path]]
    return sorted(owned.values())

def _quoted(value):
    return json.encode(value)

def _jet_hook(target, ctx, resolved, _capability, _what, shared):
    if JuliaInfo not in target:
        return without(resolved, "jet")
    info = target[JuliaInfo]
    config = ctx.actions.declare_file(target.label.name + "-jet-config.toml")
    settings = ctx.actions.args()
    settings.set_param_file_format("multiline")
    settings.add_joined(sorted(info.includes.to_list()), join_with = ",", map_each = _quoted, format_joined = "includes = [%s]", omit_if_empty = False)
    settings.add(json.encode(_jet_roots(target, ctx, shared.path_to_file)), format = "roots = %s")
    ctx.actions.write(config, settings)
    tool_files = []
    inputs = []
    stage(tool_files, inputs, "dx-jet/config.toml", config)
    for f in info.srcs.to_list():
        if not f.is_directory:
            stage(tool_files, inputs, _JET_RF + rlocation_path(ctx, f), f)
    return real_context(
        tool_files = tool_files,
        inputs = inputs,
        dep_lists = [
            (info.transitive_srcs, jet_source_line),
            (depset([f for f in info.runfiles.files.to_list() if jet_project_line(f) != None]), jet_source_line),
        ],
    )

HOOK_ORDER = ["jet"]

HOOKS = {"jet": _jet_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_julia_format_aspect = real_make_aspect(_CFG, "real_julia_format")

real_julia_lint_aspect = real_make_aspect(_CFG, "real_julia_lint")

real_julia_typecheck_aspect = real_make_aspect(_CFG, "real_julia_typecheck")
