"""Fortran real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "flang": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "fortitude": {
        "config": real_config_flag("//config:config_fortitude"),
        "kind": "file",
        "resources": "tiny",
    },
}

SHARD_SPECS = {
    "real_fortran_lint": {
        "capability": "lint",
        "doc": "Additive Fortran lint family aspect (fortitude).",
    },
    "real_fortran_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Fortran typecheck family aspect (flang replay of the compile action).",
        "requires": [compile_check_aspect],
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "fortran",
    hook_order = ["flang"],
    context_hooks = {"flang": compile_check_hook("flang")},
)

MEMBER = real_member(_CFG)

real_fortran_lint_aspect = real_make_aspect(_CFG, "real_fortran_lint")

real_fortran_typecheck_aspect = real_make_aspect(_CFG, "real_fortran_typecheck")
