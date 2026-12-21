"""Python real quality aspects."""

load("@rules_py//py:defs.bzl", _PyInfo = "PyInfo")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_resolve_list", "real_search_list")

visibility(["//core/quality/testdata", "//python/tests", "//tools/testing/conformance", "@dx_quality//..."])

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
        "reads_sources": True,
        "resources": "tiny",
        "shard": "py",
    },
    "ty": {
        "config": real_config_flag("//config:config_ty"),
        "engine": "split",
        "kind": "file",
        "reads_resolves": True,
        "reads_search_paths": True,
        "reads_sources": True,
        "resources": "tiny",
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

def ty_search_lines(f, workspace_name):
    """Returns one transitive source's ty search lines: a tree artifact's search path, or `import<TAB>directory` for each import root above a generated or external source file, the main repository's imports under workspace_name."""
    if f.is_directory:
        return f.path if f.short_path.endswith(".install") else f.dirname
    if f.is_source and not f.path.startswith("external/"):
        return None
    root = f.root.path
    parts = [part for part in f.dirname.removeprefix(root).split("/") if part]
    if len(parts) > 1 and parts[0] == "external":
        imported = parts[1]
        base = "/".join([part for part in [root, "external", imported] if part])
        parts = parts[2:]
    else:
        imported = workspace_name
        base = root
    lines = [imported + "\t" + base]
    for part in parts:
        imported += "/" + part
        base += "/" + part
        lines.append(imported + "\t" + base)
    return lines

def _ty_hook(target, ctx, _resolved, _capability, _what, _shared):
    if _PyInfo not in target:
        return real_context()
    info = target[_PyInfo]
    transitive = getattr(info, "transitive_sources", None)
    if transitive == None:
        return real_context()
    stubs = getattr(info, "transitive_pyi_files", None)
    sources = depset(transitive = [transitive] + ([stubs] if stubs else []))
    workspace_name = ctx.workspace_name
    return real_context(
        resolve_lists = [real_resolve_list(sources, ["py", "pyi"])],
        search_lists = [real_search_list(sources, lambda f: ty_search_lines(f, workspace_name), getattr(info, "imports", depset()))],
    )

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
