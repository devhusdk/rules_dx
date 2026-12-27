"""Julia real quality aspects."""

load("@rules_julia//julia:julia_info.bzl", "JuliaInfo")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load("//core/quality:carried_tools.bzl", "carried_tools_aspect")
load("//core/quality:family_hooks.bzl", "LISTED_ONLY", "stage", "upstream_files", "without")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_target_tool")
load("//julia/private:source_specs.bzl", "JULIA_SOURCE_SPECS")

visibility(["//core/quality/testdata", "//julia/tests", "//tools/testing/conformance"])

_PROJECT = LOCK_REGISTRY["julia"]["manifest"]

_PACKAGE_FILES = ["JLL.toml"] + [prefix + name for prefix in ["", "Julia"] for name in [_PROJECT, "Artifacts.toml"]]

TOOLS = {
    "jet": {
        "fallback": "@rules_dx//config:tool_jet_default",
        "kind": "setting",
        "resources": "analyzer",
    },
    "julialint": {
        "fallback": "@rules_dx//config:tool_julialint_default",
        "kind": "setting",
        "resources": "medium",
    },
    "julia_format": {
        "kind": "setting",
        "resources": "medium",
        "target_tool": real_target_tool("julia_library, julia_binary or julia_test", "@rules_dx//julia:defs.bzl", "@rules_dx//config:tool_julia_format_fallback"),
    },
}

_JET_RF = "dx-jet/rf/"

def jet_source_line(f):
    """Stages one dependency source of a JET target below dx-jet/rf."""
    if f.is_directory:
        return None
    return _JET_RF + runfiles_path("_main", f.short_path) + "\t" + f.path

def jet_package_line(f, artifact_depots):
    """Stages the TOML files and artifacts Julia loads a package with, leaving out the toolchain's own stdlib."""
    if "/share/julia/" in f.short_path:
        return None
    path = runfiles_path("_main", f.short_path)
    if f.basename in _PACKAGE_FILES or any([path.startswith(depot + "/artifacts/") for depot in artifact_depots]):
        return jet_source_line(f)
    return None

def _jet_depot(depot):
    """Returns the path below dx-jet/rf of the depot that holds one precompiled package."""
    return _quoted(runfiles_path("_main", depot.short_path))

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
        return without(resolved, "jet", LISTED_ONLY)
    info = target[JuliaInfo]
    precompiled = depset(transitive = [dep[JuliaInfo].depots for dep in getattr(ctx.rule.attr, "deps", []) if JuliaInfo in dep])
    config = ctx.actions.declare_file(target.label.name + "-jet-config.toml")
    settings = ctx.actions.args()
    settings.set_param_file_format("multiline")
    settings.add_joined(info.includes, join_with = ",", map_each = _quoted, format_joined = "includes = [%s]", omit_if_empty = False)
    settings.add_joined(info.artifact_depots, join_with = ",", map_each = _quoted, format_joined = "depots = [%s]", omit_if_empty = False)
    settings.add_joined(precompiled, join_with = ",", map_each = _jet_depot, format_joined = "precompiled = [%s]", omit_if_empty = False, expand_directories = False)
    settings.add(json.encode(_jet_roots(target, ctx, shared.path_to_file)), format = "roots = %s")
    ctx.actions.write(config, settings)
    artifact_depots = info.artifact_depots.to_list()
    package_files = [f for f in info.runfiles.files.to_list() if jet_package_line(f, artifact_depots) != None]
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
            (depset(package_files), jet_source_line),
            (precompiled, jet_source_line),
        ],
    )

HOOK_ORDER = ["jet"]

HOOKS = {"jet": _jet_hook}

_KINDS = ["julia_binary", "julia_library", "julia_test"]

julia_carried_tools_aspect = carried_tools_aspect([Label("//julia/private:defs.bzl")], TOOLS, _KINDS)

SHARD_SPECS = {
    "real_julia_format": {"capability": "format", "requires": [julia_carried_tools_aspect]},
}

def _julia_sources(target, ctx):
    """Recognizes a plain julia_library, julia_binary or julia_test."""
    if JuliaInfo not in target or ctx.rule.kind not in _KINDS:
        return None
    main = getattr(ctx.rule.files, "main", None) or []
    return upstream_files({f: True for f in ctx.rule.files.srcs + main}.keys(), "julia", JULIA_SOURCE_SPECS)

RECOGNIZER = _julia_sources

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "julia",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_julia_format_aspect = real_make_aspect(_CFG, "real_julia_format")

real_julia_lint_aspect = real_make_aspect(_CFG, "real_julia_lint")

real_julia_typecheck_aspect = real_make_aspect(_CFG, "real_julia_typecheck")
