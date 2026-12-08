"""Fortran real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

TOOLS = {
    "flang": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "fortran",
        "split_typecheck": True,
    },
    "fortitude": {
        "attr": attr.label(default = "//config:tool_fortitude", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_fortitude"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "fortran",
    },
}

SHARD_SPECS = {
    "real_fortran_lint": {
        "capability": "lint",
        "doc": "Additive Fortran lint family aspect (fortitude).",
        "shard": "fortran",
    },
    "real_fortran_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Fortran typecheck family aspect (flang replay of the compile action).",
        "requires": [compile_check_aspect],
        "shard": "fortran",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = ["flang"],
    context_hooks = {"flang": compile_check_hook("flang")},
)

MEMBER = real_member(_CFG)

real_fortran_lint_aspect = real_make_aspect(_CFG, "real_fortran_lint")

real_fortran_typecheck_aspect = real_make_aspect(_CFG, "real_fortran_typecheck")
