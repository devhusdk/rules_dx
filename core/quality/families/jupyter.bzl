"""Jupyter notebook real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility("public")

TOOLS = {
    "ruff": {
        "classes": ["jupyter"],
        "kind": "file",
        "resources": "tiny",
    },
    "ty": {
        "classes": ["jupyter"],
        "kind": "file",
        "resources": "tiny",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "jupyter",
)

MEMBER = real_member(_CFG)

RUFF_MEMBER = real_member(_CFG, ["real_jupyter_format", "real_jupyter_lint"])

TY_MEMBER = real_member(_CFG, ["real_jupyter_typecheck"])

real_jupyter_format_aspect = real_make_aspect(_CFG, "real_jupyter_format")

real_jupyter_lint_aspect = real_make_aspect(_CFG, "real_jupyter_lint")

real_jupyter_typecheck_aspect = real_make_aspect(_CFG, "real_jupyter_typecheck")
