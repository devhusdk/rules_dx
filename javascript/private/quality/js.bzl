"""JavaScript and TypeScript real quality aspects."""

load("@aspect_rules_js//js:providers.bzl", "JsInfo")
load("//core/quality:family_hooks.bzl", "default_files_hook", "upstream_files", "without")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//javascript/private:source_specs.bzl", "JS_LIBRARY_SOURCE_SPECS", "TS_SOURCE_SPECS")
load("//typescript/private/quality:tsc.bzl", "FRAMEWORKS", "TscInfo", "is_ts_project", "tsc_aspect")

visibility(["//avro/tests/conformance", "//core/quality", "//core/quality/testdata", "//php/tests/conformance", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "eslint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "node",
        "shard": "eslint",
    },
    "gplint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "medium",
        "shard": "gplint",
    },
    "graphql_eslint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "heavy",
        "shard": "graphql_eslint",
    },
    "prettier": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "light",
        "shard": "prettier",
    },
    "redocly": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "light",
        "shard": "redocly",
    },
    "remark": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "light",
        "shard": "remark",
    },
    "stylelint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "medium",
        "shard": "stylelint",
    },
    "tsc": {
        "kind": "upstream",
        "resources": "heavy",
        "shard": "js",
    },
}

SHARD_SPECS = {
    "real_js_eslint_lint": {
        "capability": "lint",
        "requires": [tsc_aspect],
        "shard": "eslint",
    },
    "real_js_gplint_lint": {
        "capability": "lint",
        "shard": "gplint",
    },
    "real_js_graphql_eslint_lint": {
        "capability": "lint",
        "shard": "graphql_eslint",
    },
    "real_js_graphql_eslint_typecheck": {
        "capability": "typecheck",
        "shard": "graphql_eslint",
    },
    "real_js_prettier_format": {
        "capability": "format",
        "shard": "prettier",
    },
    "real_js_redocly_lint": {
        "capability": "lint",
        "shard": "redocly",
    },
    "real_js_remark_format": {
        "capability": "format",
        "shard": "remark",
    },
    "real_js_stylelint_lint": {
        "capability": "lint",
        "shard": "stylelint",
    },
    "real_js_typecheck": {
        "doc": "Additive TypeScript typecheck family aspect (delegated tsc over typescript_library and js_library).",
        "requires": [tsc_aspect],
    },
}

_PROGRAM_KINDS = ["js_binary", "js_test"]

_NO_TSC_REASONS = {kind: "list them in a js_library or ts_project to type-check them" for kind in _PROGRAM_KINDS} | {
    "js_library": "give the target one tsconfig.json, in srcs or as a ts_config in deps, to type-check them",
}

def _tsc_hook(target, ctx, resolved, _capability, _what, _shared):
    if TscInfo not in target:
        return without(resolved, "tsc", _NO_TSC_REASONS.get(ctx.rule.kind, ""))
    info = target[TscInfo]
    return real_context(
        upstream = info.logs,
        late_tool_files = [("dx-tsc/exit/%d" % i, status) for i, status in enumerate(info.statuses)],
        late_inputs = info.logs + info.statuses,
    )

def _eslint_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if TscInfo not in target or target[TscInfo].tsconfig == None:
        return real_context()
    return real_context(
        late_staged = [target[TscInfo].inputs],
        env = [["DX_ESLINT_TYPED", "1"]],
    )

HOOK_ORDER = ["eslint", "tsc", "redocly"]

HOOKS = {
    "eslint": _eslint_hook,
    "tsc": _tsc_hook,
    "redocly": default_files_hook(["yaml", "yml", "json"]),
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

real_js_gplint_lint_aspect = real_make_aspect(_CFG, "real_js_gplint_lint")

real_js_graphql_eslint_lint_aspect = real_make_aspect(_CFG, "real_js_graphql_eslint_lint")

real_js_graphql_eslint_typecheck_aspect = real_make_aspect(_CFG, "real_js_graphql_eslint_typecheck")

real_js_prettier_format_aspect = real_make_aspect(_CFG, "real_js_prettier_format")

real_js_redocly_lint_aspect = real_make_aspect(_CFG, "real_js_redocly_lint")

real_js_remark_format_aspect = real_make_aspect(_CFG, "real_js_remark_format")

real_js_stylelint_lint_aspect = real_make_aspect(_CFG, "real_js_stylelint_lint")

real_js_typecheck_aspect = real_make_aspect(_CFG, "real_js_typecheck")
