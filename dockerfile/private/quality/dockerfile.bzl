"""Dockerfile real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "hadolint": {
        "config": real_config_flag("//config:config_hadolint"),
        "kind": "file",
        "resources": "light",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["dockerfile"],
        "config": real_config_flag("//config:config_trivy_config"),
        "kind": "file",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_dockerfile_lint": {
        "capability": "lint",
        "doc": "Additive Dockerfile lint family aspect (hadolint, trivy).",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "dockerfile",
)

MEMBER = real_member(_CFG)

real_dockerfile_lint_aspect = real_make_aspect(_CFG, "real_dockerfile_lint")
