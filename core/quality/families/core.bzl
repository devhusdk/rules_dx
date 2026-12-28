"""Core real quality aspects."""

load("//core/quality:carried_tools.bzl", "carried_tools_aspect")
load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:pipeline.bzl", "real_request_tool_env", "restrict_pipeline_classes")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list", "real_run_tool", "real_target_tool")
load("//core/quality:sources.bzl", "QualityToolsInfo")

visibility("public")

TOOLS = {
    "actionlint": {
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "asciidoctor": {
        "capabilities": ["lint"],
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "kind": "setting",
        "resources": "light",
        "shard": "asciidoctor",
        "target_tool": real_target_tool("asciidoc_library", "@rules_dx//asciidoc:defs.bzl", "@rules_dx//config:tool_asciidoctor_fallback"),
    },
    "biome": {
        "kind": "file",
        "resources": "tiny",
        "shard": "biome",
    },
    "buildifier": {
        "kind": "file",
        "resources": "tiny",
        "shard": "core",
    },
    "docstrfmt": {
        "capabilities": ["format"],
        "kind": "executable",
        "resources": "light",
        "shard": "docstrfmt",
    },
    "lychee": {
        "capabilities": ["lint"],
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "markdown_check": {
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "notebook_outputs": {
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "schema_check": {
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "taplo": {
        "kind": "file",
        "resources": "tiny",
        "shard": "core",
    },
    "tombi": {
        "kind": "file",
        "resources": "tiny",
        "shard": "core",
    },
    "vale": {
        "kind": "file",
        "resources": "light",
        "shard": "vale",
    },
    "zizmor": {
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
}

_LINT_TOOL_ATTRS = {
    "actionlint": {
        "_actionlint_shellcheck": attr.label(default = "//config:tool_shellcheck", doc = "The pinned shellcheck actionlint runs on run: blocks."),
    },
    "taplo": {
        "_taplo_lint_schema": attr.label(default = "//core/quality/schema:taplo_lint.schema.json", allow_single_file = True, doc = "The accept-all schema taplo lint validates against, so a #:schema directive is never fetched."),
    },
}

asciidoc_carried_tools_aspect = carried_tools_aspect([Label("//asciidoc/private:library.bzl")], TOOLS)

rst_carried_tools_aspect = carried_tools_aspect([Label("//rst/private:library.bzl")], {}, helpers = ["rst2html"])

SHARD_SPECS = {
    "real_asciidoctor_lint": {
        "requires": [asciidoc_carried_tools_aspect],
    },
    "real_format": {
        "capability": "format",
        "shard": "core",
        "suffix": "",
    },
    "real_lint": {
        "capability": "lint",
        "shard": "core",
        "suffix": "",
        "tool_attrs": _LINT_TOOL_ATTRS,
    },
    "real_typecheck": {
        "capability": "typecheck",
        "shard": "core",
        "suffix": "",
    },
    "real_vale_lint": {
        "requires": [asciidoc_carried_tools_aspect, rst_carried_tools_aspect],
    },
}

_VALE_CONVERTERS = {
    "asciidoc": ("asciidoctor", "asciidoc_library", "@rules_dx//asciidoc:defs.bzl"),
    "rst": ("rst2html", "rst_library", "@rules_dx//rst:defs.bzl"),
}

def _vale_hook(target, _ctx, resolved, _capability, _what, shared):
    tools = target[QualityToolsInfo] if QualityToolsInfo in target else None
    classes = [class_id for stage in resolved if stage["tool"] == "vale" for class_id in stage["classes"]]
    converters = []
    missing = []
    notes = []
    for class_id, (name, owner, defs) in _VALE_CONVERTERS.items():
        if class_id not in classes:
            continue
        if tools != None and name in tools.tools:
            converters.append((name, real_run_tool(tools.tools[name], tools.files[name])))
            continue
        missing.append(class_id)
        paths = [f.short_path for f in shared.direct_files[class_id]]
        notes.append("vale on " + " ".join(paths) + ": skipped, " + class_id + " files need " + name + "; own them with " + owner + " from " + defs)
    return real_context(
        resolved = restrict_pipeline_classes(
            resolved,
            {"vale": [class_id for class_id in classes if class_id not in missing]},
            {class_id: [f.short_path for f in files] for class_id, files in shared.direct_files.items()},
        ) if missing else None,
        run_tools = [converter for (_, converter) in converters],
        options = {"path_tools": [(name, converter.files_to_run.executable) for (name, converter) in converters]},
        notes = notes,
    )

def _actionlint_hook(_target, ctx, _resolved, _capability, _what, _shared):
    shellcheck = quality_tool_single_file(ctx.attr._actionlint_shellcheck, "shellcheck")
    return real_context(
        inputs = [shellcheck],
        options = {"path_tools": [("shellcheck", shellcheck)]},
    )

_TAPLO_LINT_SCHEMA = "dx-taplo-lint/schema.json"

def _taplo_hook(_target, ctx, _resolved, capability, _what, _shared):
    if capability != "lint":
        return real_context()
    tool_files = []
    inputs = []
    stage(tool_files, inputs, _TAPLO_LINT_SCHEMA, ctx.file._taplo_lint_schema)
    return real_context(tool_files = tool_files, inputs = inputs)

def _schema_lists(ctx):
    return [real_resolve_list(depset(getattr(ctx.rule.files, "schemas", [])), ["json"])]

def _tombi_hook(_target, ctx, _resolved, capability, _what, _shared):
    if capability != "lint":
        return real_context()
    return real_context(resolve_lists = _schema_lists(ctx))

def _is_helm_data(path, chart):
    """Whether a chart file is plain YAML or JSON. Files under the chart's templates hold Go template text."""
    if path.rpartition(".")[2] not in ["json", "yaml", "yml"]:
        return False
    return not path.startswith(chart) or "templates" not in path[len(chart):].split("/")[:-1]

def _schema_check_hook(target, ctx, resolved, _capability, _what, shared):
    chart = target.label.package + "/" if target.label.package else ""
    skipped = {f.short_path: True for f in shared.direct_files.get("helm", []) if not _is_helm_data(f.short_path, chart)}
    kept = []
    for stage in resolved:
        if stage["tool"] == "schema_check":
            sources = [path for path in stage["sources"] if path not in skipped]
            if len(sources) == 0:
                continue
            stage = dict(stage, sources = sources)
        kept.append(stage)
    return real_context(resolved = kept, resolve_lists = _schema_lists(ctx))

_LINKS_LIBRARIES = {
    "asciidoc": "asciidoc_library from @rules_dx//asciidoc:defs.bzl",
    "html": "html_library from @rules_dx//core:defs.bzl",
    "mdx": "mdx_library from @rules_dx//mdx:defs.bzl",
    "rst": "rst_library from @rules_dx//rst:defs.bzl",
}

def _lychee_hook(_target, ctx, resolved, _capability, _what, shared):
    site_root = getattr(ctx.rule.attr, "site_root", "")
    site_builder = getattr(ctx.rule.attr, "site_builder", "")
    built = [real_request_tool_env("DX_SITE_BUILDER", site_builder)] if site_builder else []
    classes = [class_id for stage in resolved if stage["tool"] == "lychee" for class_id in stage["classes"]]
    needs_root = [class_id for class_id in classes if class_id in _LINKS_LIBRARIES]
    if not needs_root:
        return real_context(env = ([real_request_tool_env("DX_SITE_ROOT", site_root)] if site_root else []) + built)
    if hasattr(ctx.rule.attr, "links"):
        return real_context(env = [real_request_tool_env("DX_SITE_ROOT", site_root)] + built)
    direct_paths = {class_id: [f.short_path for f in files] for class_id, files in shared.direct_files.items()}
    return real_context(
        resolved = restrict_pipeline_classes(resolved, {"lychee": [class_id for class_id in classes if class_id not in needs_root]}, direct_paths),
        notes = [
            "lychee on " + " ".join(direct_paths[class_id]) + ": skipped, this rule cannot list the files a page links to; own them with " + _LINKS_LIBRARIES[class_id] + " to check their links"
            for class_id in needs_root
        ],
    )

HOOK_ORDER = ["actionlint", "lychee", "schema_check", "taplo", "tombi", "vale"]

HOOKS = {
    "actionlint": _actionlint_hook,
    "lychee": _lychee_hook,
    "schema_check": _schema_check_hook,
    "taplo": _taplo_hook,
    "tombi": _tombi_hook,
    "vale": _vale_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    every_language = True,
)

def _group_member(group):
    """Returns the member that runs the shards of one shard group."""
    return real_member(_CFG, [name for name, shard in _CFG.shards.items() if shard["shard"] == group])

MEMBER = _group_member("core")

ASCIIDOCTOR_MEMBER = _group_member("asciidoctor")

BIOME_MEMBER = _group_member("biome")

DOCSTRFMT_MEMBER = _group_member("docstrfmt")

LINT_MEMBER = real_member(_CFG, ["real_lint"])

LYCHEE_MEMBER = real_member(real_config(
    tools = {"lychee": TOOLS["lychee"]},
    shard_specs = {"real_lychee_lint": {"capability": "lint", "shard": "core", "suffix": ""}},
    hook_order = ["lychee"],
    context_hooks = {"lychee": _lychee_hook},
    every_language = True,
))

SCHEMA_CHECK_MEMBER = real_member(_CFG, ["real_typecheck"])

VALE_MEMBER = _group_member("vale")

real_lint_aspect = real_make_aspect(_CFG, "real_lint")

real_format_aspect = real_make_aspect(_CFG, "real_format")

real_typecheck_aspect = real_make_aspect(_CFG, "real_typecheck")

real_asciidoctor_lint_aspect = real_make_aspect(_CFG, "real_asciidoctor_lint")

real_biome_format_aspect = real_make_aspect(_CFG, "real_biome_format")

real_biome_lint_aspect = real_make_aspect(_CFG, "real_biome_lint")

real_docstrfmt_format_aspect = real_make_aspect(_CFG, "real_docstrfmt_format")

real_vale_lint_aspect = real_make_aspect(_CFG, "real_vale_lint")
