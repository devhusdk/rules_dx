"""Python real quality aspects."""

load("@rules_py//py:defs.bzl", _PyInfo = "PyInfo")
load("//core/quality:families/jupyter.bzl", _JUPYTER_TOOLS = "TOOLS")
load("//core/quality:family_hooks.bzl", "upstream_files")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list", "real_search_list")

visibility(["//core/quality/testdata", "//python/tests", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "pydoclint": {
        "kind": "executable",
        "resources": "medium",
    },
} | {tool: row | {"classes": ["python", "python_stub"]} for tool, row in _JUPYTER_TOOLS.items()}

SHARD_SPECS = {
    "real_python_format": {"capability": "format"},
    "real_python_typecheck": {"capability": "typecheck"},
    "real_python_lint": {"capability": "lint"},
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

_VENV_KIND = "_py_venv_lib"

def _python_sources(target, ctx):
    """Recognizes a plain Python target; the venv library next to each py_binary and py_test repeats their sources, so it owns none."""
    if ctx.rule.kind == _VENV_KIND:
        return upstream_files([], "python")
    if _PyInfo not in target:
        return None
    groups = [getattr(ctx.rule.files, name, None) for name in ["srcs", "pyi_srcs", "main"]]
    if groups[0] == None:
        return None
    return upstream_files({f: True for group in groups if group != None for f in group}.keys(), "python")

RECOGNIZER = _python_sources

HOOK_ORDER = ["ty"]

HOOKS = {"ty": _ty_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "py",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_python_format_aspect = real_make_aspect(_CFG, "real_python_format")

real_python_lint_aspect = real_make_aspect(_CFG, "real_python_lint")

real_python_typecheck_aspect = real_make_aspect(_CFG, "real_python_typecheck")
