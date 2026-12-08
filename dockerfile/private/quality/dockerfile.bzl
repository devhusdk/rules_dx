"""Dockerfile real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")

TOOLS = {
    "hadolint": {
        "attr": attr.label(default = "//config:tool_hadolint", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_hadolint"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "dockerfile",
    },
    "trivy_config": {
        "attr": attr.label(default = "//config:tool_trivy", allow_single_file = True, cfg = "exec"),
        "classes": ["dockerfile"],
        "config": real_config_flag("//config:config_trivy_config"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "dockerfile",
    },
}

SHARD_SPECS = {
    "real_dockerfile_lint": {
        "capability": "lint",
        "doc": "Additive Dockerfile lint family aspect (hadolint).",
        "shard": "dockerfile",
    },
}

HOOK_ORDER = []

HOOKS = {}

def _hadolint_hook(_target, _ctx, _resolved, _capability, _what, _shared):
    return real_context()

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = ["hadolint"],
    context_hooks = {"hadolint": _hadolint_hook},
)

MEMBER = real_member(_CFG)

real_dockerfile_lint_aspect = real_make_aspect(_CFG, "real_dockerfile_lint")
