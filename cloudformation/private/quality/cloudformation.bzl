"""CloudFormation real quality aspects (cfn-lint)."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "cfn_lint": {
        "config": real_config_flag("//config:config_cfn_lint"),
        "kind": "executable",
        "resources": "medium",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["cloudformation"],
        "config": real_config_flag("//config:config_trivy_config"),
        "kind": "file",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_cloudformation_lint": {
        "capability": "lint",
        "doc": "Additive CloudFormation lint family aspect (cfn-lint).",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "cloudformation",
)

MEMBER = real_member(_CFG)

real_cloudformation_lint_aspect = real_make_aspect(_CFG, "real_cloudformation_lint")
