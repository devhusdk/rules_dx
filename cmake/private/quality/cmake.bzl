"""Cmake real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "cmakelint": {
        "config": real_config_flag("//config:config_cmakelint"),
        "kind": "executable",
        "resources": "tiny",
    },
    "gersemi": {
        "config": real_config_flag("//config:config_gersemi"),
        "kind": "file",
        "resources": "tiny",
    },
}

SHARD_SPECS = {
    "real_cmake_format": {
        "capability": "format",
        "doc": "Additive CMake format family aspect (gersemi).",
    },
    "real_cmake_lint": {
        "capability": "lint",
        "doc": "Additive CMake lint family aspect (cmakelint).",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "cmake",
)

MEMBER = real_member(_CFG)

real_cmake_format_aspect = real_make_aspect(_CFG, "real_cmake_format")

real_cmake_lint_aspect = real_make_aspect(_CFG, "real_cmake_lint")
