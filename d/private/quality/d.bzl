"""D real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

TOOLS = {
    "dfmt": {
        "attr": attr.label(default = "//config:tool_dfmt", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "d",
    },
    "dscanner": {
        "attr": attr.label(default = "//config:tool_dscanner", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "d",
    },
    "ldc": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "d",
        "split_typecheck": True,
    },
}

SHARD_SPECS = {
    "real_d_typecheck": {
        "capability": "typecheck",
        "doc": "Additive D typecheck family aspect (ldc replay of the compile action).",
        "requires": [compile_check_aspect],
        "shard": "d",
    },
    "real_d_format": {
        "capability": "format",
        "doc": "Additive D format family aspect (dfmt, typos).",
        "shard": "d",
    },
    "real_d_lint": {
        "capability": "lint",
        "doc": "Additive D lint family aspect (dscanner, typos).",
        "shard": "d",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = ["ldc"],
    context_hooks = {"ldc": compile_check_hook("ldc")},
)

MEMBER = real_member(_CFG)

real_d_format_aspect = real_make_aspect(_CFG, "real_d_format")

real_d_lint_aspect = real_make_aspect(_CFG, "real_d_lint")

real_d_typecheck_aspect = real_make_aspect(_CFG, "real_d_typecheck")
