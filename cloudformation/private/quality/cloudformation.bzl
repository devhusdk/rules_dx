"""CloudFormation real quality aspects (cfn-lint)."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

TOOLS = {
    "cfn_lint": {
        "attr": attr.label(default = "//config:tool_cfn_lint", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_cfn_lint"),
        "engine": "split",
        "kind": "executable",
        "reads_sources": True,
        "resources": "medium",
        "shard": "cloudformation",
    },
    "trivy_config": {
        "attr": attr.label(default = "//config:tool_trivy", allow_single_file = True, cfg = "exec"),
        "classes": ["cloudformation"],
        "config": real_config_flag("//config:config_trivy_config"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "cloudformation",
    },
}

SHARD_SPECS = {
    "real_cloudformation_lint": {
        "capability": "lint",
        "doc": "Additive CloudFormation lint family aspect (cfn-lint).",
        "shard": "cloudformation",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_cloudformation_lint_aspect = real_make_aspect(_CFG, "real_cloudformation_lint")
