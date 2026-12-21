"""SQL real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")
load("//sql/private:providers.bzl", "SQLFLUFF_DIALECTS", "SqlDialectInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "sqlfluff": {
        "config": real_config_flag("//config:config_sqlfluff"),
        "engine": "split",
        "kind": "executable",
        "resources": "medium",
        "shard": "sql",
    },
}

SHARD_SPECS = {
    "real_sql_format": {
        "capability": "format",
        "doc": "Additive SQL format family aspect (sqlfluff).",
        "shard": "sql",
    },
    "real_sql_lint": {
        "capability": "lint",
        "doc": "Additive SQL lint family aspect (sqlfluff).",
        "shard": "sql",
    },
}

def _sqlfluff_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if SqlDialectInfo not in target:
        return real_context()
    return real_context(options = {"dialect": SQLFLUFF_DIALECTS[target[SqlDialectInfo].dialect]})

HOOK_ORDER = ["sqlfluff"]

HOOKS = {"sqlfluff": _sqlfluff_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_sql_format_aspect = real_make_aspect(_CFG, "real_sql_format")

real_sql_lint_aspect = real_make_aspect(_CFG, "real_sql_lint")
