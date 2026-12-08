"""Core real quality aspects."""

load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:policy.bzl", "QualityPolicyInfo")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")
load("//core/quality:sources.bzl", "QualityToolsInfo")
load("//core/quality/private:native_config_impl.bzl", "DxNativeConfigInfo", "bound_config_targets")

visibility("public")

TOOLS = {
    "actionlint": {
        "attr": attr.label(default = "//config:tool_actionlint", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "biome": {
        "attr": attr.label(default = "//config:tool_biome", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_biome"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "biome",
    },
    "buildifier": {
        "attr": attr.label(default = "//config:tool_buildifier", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_buildifier"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "docstrfmt": {
        "attr": attr.label(default = "//config:tool_docstrfmt", cfg = "exec", executable = True),
        "capabilities": ["format"],
        "config": attr.label(default = "//config:config_docstrfmt"),
        "engine": "split",
        "kind": "executable",
        "resources": "light",
        "shard": "docstrfmt",
    },
    "lychee": {
        "attr": attr.label(default = "//config:tool_lychee", allow_single_file = True, cfg = "exec"),
        "capabilities": ["lint"],
        "config": attr.label(default = "//config:config_lychee"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "markdown_check": {
        "attr": attr.label(default = "//config:tool_markdown_check", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_markdown_check"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "notebook_outputs": {
        "attr": attr.label(default = "//config:tool_notebook_outputs", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "taplo": {
        "attr": attr.label(default = "//config:tool_taplo", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_taplo"),
        "engine": "split",
        "kind": "file",
        "reads_sources": True,
        "resources": "light",
        "shard": "core",
        "split_typecheck": True,
    },
    "tombi": {
        "attr": attr.label(default = "//config:tool_tombi", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_tombi"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
    "vale": {
        "attr": attr.label(default = "//config:tool_vale", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_vale"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "vale",
    },
    "zizmor": {
        "attr": attr.label(default = "//config:tool_zizmor", allow_single_file = True, cfg = "exec"),
        "config": attr.label(default = "//config:config_zizmor"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "core",
    },
}

_LINT_ATTRS = {
    "_actionlint_shellcheck": attr.label(default = "//config:tool_shellcheck", allow_single_file = True, cfg = "exec", doc = "The pinned shellcheck actionlint runs on run: blocks."),
    "_taplo_lint_schema": attr.label(default = "//core/quality:taplo_lint.schema.json", allow_single_file = True, doc = "The accept-all schema taplo lint validates against, so a #:schema directive is never fetched."),
}

SHARD_SPECS = {
    "real_biome_format": {
        "capability": "format",
        "doc": "Biome real format aspect.",
        "shard": "biome",
    },
    "real_biome_lint": {
        "capability": "lint",
        "doc": "Biome real lint aspect.",
        "shard": "biome",
    },
    "real_docstrfmt_format": {
        "capability": "format",
        "doc": "docstrfmt real format aspect.",
        "shard": "docstrfmt",
    },
    "real_format": {
        "capability": "format",
        "doc": "Registers the exact-input real format pipeline action in dx_results.",
        "shard": "core",
        "suffix": "",
    },
    "real_lint": {
        "capability": "lint",
        "doc": "Registers the exact-input real lint pipeline action in dx_results.",
        "extra_attrs": _LINT_ATTRS,
        "shard": "core",
        "suffix": "",
    },
    "real_typecheck": {
        "capability": "typecheck",
        "doc": "Registers the exact-input real typecheck pipeline action in dx_results.",
        "shard": "core",
        "suffix": "",
    },
    "real_vale_lint": {
        "capability": "lint",
        "doc": "Vale real lint aspect.",
        "shard": "vale",
    },
}

_VALE_CONVERTERS = {
    "asciidoc": ("asciidoctor", "asciidoc_library", "@rules_dx//asciidoc:defs.bzl"),
    "rst": ("rst2html", "rst_library", "@rules_dx//rst:defs.bzl"),
}

def _vale_converters(target, stage_classes, what):
    """Returns (name, FilesToRunProvider) for each converter the stage's classes need."""
    found = []
    for cls in sorted(_VALE_CONVERTERS.keys()):
        if cls not in stage_classes:
            continue
        name, owner, defs = _VALE_CONVERTERS[cls]
        if QualityToolsInfo not in target or name not in target[QualityToolsInfo].tools:
            fail(what + ": vale: " + cls + " files need " + name + "; own them with " + owner + " from " + defs)
        found.append((name, target[QualityToolsInfo].tools[name]))
    return found

def _vale_hook(target, _ctx, resolved, _capability, what, _shared):
    converters = []
    for stage in resolved:
        if stage["tool"] == "vale":
            for converter in _vale_converters(target, stage["classes"], what):
                if converter[0] not in [c[0] for c in converters]:
                    converters.append(converter)
    return real_context(
        inputs = [converter.executable for (_, converter) in converters],
        run_tools = converters,
        options = {"path_tools": [(name, converter.executable) for (name, converter) in converters]},
    )

def _actionlint_hook(_target, ctx, _resolved, _capability, _what, _shared):
    return real_context(
        inputs = [ctx.file._actionlint_shellcheck],
        options = {"path_tools": [("shellcheck", ctx.file._actionlint_shellcheck)]},
    )

_TAPLO_SCHEMAS_ROOT = "dx-taplo-schemas"
_TAPLO_LINT_SCHEMA = "dx-taplo-lint/schema.json"

def _taplo_hook(target, ctx, _resolved, capability, what, _shared):
    tool_files = []
    inputs = []
    if capability == "lint":
        stage(tool_files, inputs, _TAPLO_LINT_SCHEMA, ctx.file._taplo_lint_schema)
        return real_context(tool_files = tool_files, inputs = inputs)
    if capability != "typecheck":
        return real_context()
    bound = bound_config_targets(ctx.rule.attr, ctx.attr._policy[QualityPolicyInfo].configs, what)
    if "check_jsonschema" in bound:
        info = bound["check_jsonschema"][DxNativeConfigInfo]
        package = info.config.short_path.rpartition("/")[0]
        base = package + "/" if package else ""
        for f in info.closure.to_list():
            if f == info.config:
                rel = "schemas.json"
            elif f.short_path.startswith(base):
                rel = f.short_path[len(base):]
            else:
                fail(what + ": taplo: json_schemas file " + f.short_path + " is outside " + base)
            stage(tool_files, inputs, _TAPLO_SCHEMAS_ROOT + "/" + rel, f)
    return real_context(
        resolve_lists = [real_resolve_list(target[DefaultInfo].files, ["json"])],
        tool_files = tool_files,
        inputs = inputs,
    )

HOOK_ORDER = ["actionlint", "taplo", "vale"]

HOOKS = {
    "actionlint": _actionlint_hook,
    "taplo": _taplo_hook,
    "vale": _vale_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

def _group_member(group):
    """Returns the member that runs the shards of one shard group."""
    return real_member(_CFG, [name for name in SHARD_SPECS if SHARD_SPECS[name]["shard"] == group])

MEMBER = _group_member("core")

BIOME_MEMBER = _group_member("biome")

DOCSTRFMT_MEMBER = _group_member("docstrfmt")

VALE_MEMBER = _group_member("vale")

real_lint_aspect = real_make_aspect(_CFG, "real_lint")

real_format_aspect = real_make_aspect(_CFG, "real_format")

real_typecheck_aspect = real_make_aspect(_CFG, "real_typecheck")

real_biome_format_aspect = real_make_aspect(_CFG, "real_biome_format")

real_biome_lint_aspect = real_make_aspect(_CFG, "real_biome_lint")

real_docstrfmt_format_aspect = real_make_aspect(_CFG, "real_docstrfmt_format")

real_vale_lint_aspect = real_make_aspect(_CFG, "real_vale_lint")
