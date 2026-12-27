"""JavaScript and TypeScript real quality aspects."""

load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("//core/quality:families/web.bzl", _WEB_HOOKS = "HOOKS", _WEB_HOOK_ORDER = "HOOK_ORDER", _WEB_SHARD_SPECS = "SHARD_SPECS", _WEB_TOOLS = "TOOLS")
load("//core/quality:family_hooks.bzl", "upstream_files", "without")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//javascript/private:source_specs.bzl", "JS_LIBRARY_SOURCE_SPECS", "TS_SOURCE_SPECS")
load("//javascript/private/quality:tsc.bzl", "FRAMEWORKS", "TscInfo", "is_ts_project", "tsc_aspect")

visibility(["//astro/private", "//avro/tests/conformance", "//core/quality", "//core/quality/testdata", "//mdx/private", "//php/tests/conformance", "//qt/private", "//svelte/private", "//tools/testing/conformance", "//typescript/private/quality", "//vue/private", "@dx_quality//..."])

TOOLS = _WEB_TOOLS | {
    "eslint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "node",
        "shard": "eslint",
    },
    "remark": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "light",
        "shard": "remark",
    },
    "tsc": {
        "kind": "upstream",
        "resources": "heavy",
        "shard": "js",
    },
}

SHARD_SPECS = _WEB_SHARD_SPECS | {
    "real_js_eslint_lint": {
        "capability": "lint",
        "requires": [tsc_aspect],
        "shard": "eslint",
    },
    "real_js_remark_format": {
        "capability": "format",
        "shard": "remark",
    },
    "real_js_typecheck": {
        "doc": "Additive TypeScript typecheck family aspect (delegated tsc over typescript_library and js_library).",
        "requires": [tsc_aspect],
    },
}

_PROGRAM_KINDS = ["js_binary", "js_test"]

def _tsc_hook(target, ctx, resolved, _capability, _what, _shared):
    if TscInfo not in target:
        return without(resolved, "tsc", "list them in a js_library or ts_project to type-check them" if ctx.rule.kind in _PROGRAM_KINDS else "the target has no js_library or ts_project to type-check")
    info = target[TscInfo]
    if info.skipped:
        return without(resolved, "tsc", info.skipped)
    dep_sources = [info.dep_sources] if info.dep_sources != None else []
    return real_context(
        upstream = info.logs,
        late_tool_files = [("dx-tsc/exit/%d" % i, status) for i, status in enumerate(info.statuses)] + [("dx-tsc/dep_sources", f) for f in dep_sources],
        late_inputs = info.logs + info.statuses + dep_sources,
    )

def _eslint_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if TscInfo not in target or target[TscInfo].tsconfig == None:
        return real_context()
    return real_context(
        late_staged = [target[TscInfo].inputs],
        env = [
            ["DX_ESLINT_TSCONFIG", target[TscInfo].tsconfig],
            # Why: rules_js guards the folder a tool starts in, here the scratch, whose npm packages are links out of it. eslint.mjs follows such a link into the exec root, where the guard takes over.
            ["JS_BINARY__FS_PATCH_ROOTS", "${execroot}"],
        ],
    )

HOOK_ORDER = ["eslint", "tsc"] + _WEB_HOOK_ORDER

HOOKS = _WEB_HOOKS | {
    "eslint": _eslint_hook,
    "tsc": _tsc_hook,
}

_SPECS = JS_LIBRARY_SOURCE_SPECS + TS_SOURCE_SPECS + [(framework, framework) for framework in FRAMEWORKS]

def _js_sources(target, ctx):
    """Recognizes a plain js_library, ts_project, js_binary or js_test."""
    if ctx.rule.kind in _PROGRAM_KINDS:
        srcs = getattr(ctx.rule.files, "entry_point", None)
    elif JsInfo in target and (ctx.rule.kind == "js_library" or is_ts_project(ctx.rule.attr)):
        srcs = ctx.rule.files.srcs
    else:
        return None
    return None if srcs == None else upstream_files(srcs, "js", _SPECS)

RECOGNIZER = _js_sources

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_js_eslint_lint_aspect = real_make_aspect(_CFG, "real_js_eslint_lint")

real_js_graphql_eslint_lint_aspect = real_make_aspect(_CFG, "real_js_graphql_eslint_lint")

real_js_graphql_eslint_typecheck_aspect = real_make_aspect(_CFG, "real_js_graphql_eslint_typecheck")

real_js_prettier_format_aspect = real_make_aspect(_CFG, "real_js_prettier_format")

real_js_redocly_lint_aspect = real_make_aspect(_CFG, "real_js_redocly_lint")

real_js_remark_format_aspect = real_make_aspect(_CFG, "real_js_remark_format")

real_js_stylelint_lint_aspect = real_make_aspect(_CFG, "real_js_stylelint_lint")

real_js_typecheck_aspect = real_make_aspect(_CFG, "real_js_typecheck")
