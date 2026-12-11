"""Python real quality aspects."""

load("@rules_py//py:defs.bzl", _PyInfo = "PyInfo")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

TOOLS = {
    "pydoclint": {
        "config": real_config_flag("//config:config_pydoclint"),
        "engine": "split",
        "kind": "executable",
        "resources": "medium",
        "shard": "py",
    },
    "ruff": {
        "capabilities": ["format", "lint"],
        "config": real_config_flag("//config:config_ruff"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "py",
    },
    "ty": {
        "config": real_config_flag("//config:config_ty"),
        "engine": "split",
        "kind": "file",
        "reads_resolves": True,
        "reads_search_paths": True,
        "reads_sources": True,
        "resources": "medium",
        "shard": "py",
        "split_typecheck": True,
    },
}

SHARD_SPECS = {
    "real_python_format": {
        "capability": "format",
        "doc": "Additive Python format family aspect (ruff format).",
        "shard": "py",
    },
    "real_python_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Python typecheck family aspect (ty).",
        "shard": "py",
    },
    "real_python_lint": {
        "capability": "lint",
        "doc": "Additive Python lint family aspect (pydoclint).",
        "shard": "py",
    },
}

def _ty_hook(target, ctx, _resolved, _capability, _what, _shared):
    if _PyInfo not in target:
        return real_context()
    transitive = getattr(target[_PyInfo], "transitive_sources", None)
    if transitive == None:
        return real_context()

    stubs = getattr(target[_PyInfo], "transitive_pyi_files", None)
    sources = depset(transitive = [transitive] + ([stubs] if stubs else []))
    search_dirs = []
    search_paths = []
    for f in sources.to_list():
        if not f.is_directory:
            continue
        search_dirs.append(f)

        search_paths.append(f.path if f.short_path.endswith(".install") else f.dirname)
    built = [f for f in sources.to_list() if not f.is_source and not f.is_directory]
    generated = [f.path for f in built]
    roots = {f.root.path: True for f in built}
    for imported in getattr(target[_PyInfo], "imports", depset()).to_list():
        repo, _, rest = imported.partition("/")
        for out_root in roots:
            root = out_root + ("" if repo == ctx.workspace_name else "/external/" + repo) + "/" + rest
            if root not in search_paths and any([path.startswith(root + "/") for path in generated]):
                search_paths.append(root)
    return real_context(early_inputs = search_dirs, resolve_lists = [real_resolve_list(sources, ["py", "pyi"])], options = {"search_paths": search_paths})

HOOK_ORDER = ["ty"]

HOOKS = {"ty": _ty_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_python_format_aspect = real_make_aspect(_CFG, "real_python_format")

real_python_lint_aspect = real_make_aspect(_CFG, "real_python_lint")

real_python_typecheck_aspect = real_make_aspect(_CFG, "real_python_typecheck")
