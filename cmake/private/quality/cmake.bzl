"""Cmake real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "cmakelint": {
        "kind": "executable",
        "resources": "tiny",
    },
    "gersemi": {
        "kind": "file",
        "resources": "tiny",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard = "cmake",
)

MEMBER = real_member(_CFG)

real_cmake_format_aspect = real_make_aspect(_CFG, "real_cmake_format")

real_cmake_lint_aspect = real_make_aspect(_CFG, "real_cmake_lint")
