"""Web real quality aspects: the tool rows and members of Prettier, Redocly, gplint, GraphQL ESLint and Stylelint; loads no JavaScript rules, so any language can use them."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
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
    "stylelint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "medium",
        "shard": "stylelint",
    },
}

SHARD_SPECS = {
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
    "real_js_stylelint_lint": {
        "capability": "lint",
        "shard": "stylelint",
    },
}

HOOK_ORDER = ["redocly"]

HOOKS = {"redocly": default_files_hook(["yaml", "yml", "json"])}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

GRAPHQL_ESLINT_MEMBER = real_member(_CFG, ["real_js_graphql_eslint_lint", "real_js_graphql_eslint_typecheck"])

PRETTIER_MEMBER = real_member(_CFG, ["real_js_prettier_format"])

PRETTIER_REDOCLY_MEMBER = real_member(_CFG, ["real_js_prettier_format", "real_js_redocly_lint"])

STYLELINT_MEMBER = real_member(_CFG, ["real_js_stylelint_lint"])

_GHERKIN_TOOLS = {
    "gplint": {
        "env": [["JS_BINARY__NO_CD_BINDIR", "1"]],
        "extra": "files",
        "kind": "executable",
        "resources": "medium",
        "shard": "gplint",
    },
}

_GHERKIN_SHARD_SPECS = {
    "real_js_gplint_lint": {
        "capability": "lint",
        "shard": "gplint",
    },
}

_GHERKIN_CFG = real_config(
    tools = _GHERKIN_TOOLS,
    shard_specs = _GHERKIN_SHARD_SPECS,
)

MEMBER = real_member(_GHERKIN_CFG)

real_js_gplint_lint_aspect = real_make_aspect(_GHERKIN_CFG, "real_js_gplint_lint")
