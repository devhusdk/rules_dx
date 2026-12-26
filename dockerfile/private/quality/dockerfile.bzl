"""Dockerfile real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility(["//core/quality", "//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "hadolint": {
        "kind": "file",
        "resources": "light",
    },
    "trivy_config": {
        "flag": "trivy",
        "classes": ["dockerfile"],
        "kind": "file",
        "resources": "light",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "dockerfile",
)

MEMBER = real_member(_CFG)

real_dockerfile_lint_aspect = real_make_aspect(_CFG, "real_dockerfile_lint")
