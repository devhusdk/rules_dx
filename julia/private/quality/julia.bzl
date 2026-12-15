"""Julia real quality aspects."""

load("@rules_julia//julia:julia_info.bzl", "JuliaInfo")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load("//core/quality:family_hooks.bzl", "stage", "without")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_target_tool")

_PROJECT = LOCK_REGISTRY["julia"]["manifest"]

TOOLS = {
    "jet": {
        "engine": "split",
        "fallback": "@rules_dx//config:tool_jet_default",
        "kind": "setting",
        "resources": "heavy",
        "shard": "julia",
        "split_typecheck": True,
    },
    "julialint": {
        "config": real_config_flag("//config:config_julialint"),
        "engine": "split",
        "fallback": "@rules_dx//config:tool_julialint_default",
        "kind": "setting",
        "resources": "medium",
        "shard": "julia",
    },
    "julia_format": {
        "engine": "split",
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

# JET stages every file at its runfiles path below dx-jet/rf, where the includes
# put it on LOAD_PATH. Every rules_dx workspace is a Bzlmod module, so the main
# repository's runfiles directory is _main; a map_each function cannot read
# ctx.workspace_name.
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

def _jet_hook(target, ctx, resolved, _capability, _what, shared):
    if JuliaInfo not in target:
        return without(resolved, "jet")
    info = target[JuliaInfo]
    config = ctx.actions.declare_file(target.label.name + "-jet-config.toml")
    ctx.actions.write(
        output = config,
        content = "includes = %s\nroots = %s\n" % (
            json.encode(sorted(info.includes.to_list())),
            json.encode(_jet_roots(target, ctx, shared.path_to_file)),
        ),
    )
    tool_files = []
    inputs = []
    stage(tool_files, inputs, "dx-jet/config.toml", config)

    # The runner drops a dependency-list file that is also a checked source, as
    # the source is staged already; JET needs the target's own files below
    # dx-jet/rf as well, for a package that imports itself by name.
    for f in info.srcs.to_list():
        if not f.is_directory:
            stage(tool_files, inputs, _JET_RF + rlocation_path(ctx, f), f)
    return real_context(
        tool_files = tool_files,
        inputs = inputs,
        dep_lists = [(info.transitive_srcs, jet_source_line), (info.runfiles.files, jet_project_line)],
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
