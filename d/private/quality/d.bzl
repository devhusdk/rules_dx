"""D real quality aspects."""

load("//core/quality:compile_check.bzl", "COMPILE_CHECK_MNEMONICS", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//d/tests", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "dscanner": {
        "kind": "file",
        "resources": "tiny",
    },
    "ldc": {
        "kind": "upstream",
        "resources": "heavy",
    },
}

SHARD_SPECS = {
    "real_d_typecheck": {
        "doc": "Additive D typecheck family aspect (ldc replay of the compile action).",
        "replayed_mnemonics": COMPILE_CHECK_MNEMONICS,
        "requires": [compile_check_aspect],
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "d",
    hook_order = ["ldc"],
    context_hooks = {"ldc": compile_check_hook("ldc")},
)

MEMBER = real_member(_CFG)

real_d_lint_aspect = real_make_aspect(_CFG, "real_d_lint")

real_d_typecheck_aspect = real_make_aspect(_CFG, "real_d_typecheck")
