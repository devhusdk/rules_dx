"""Cmake real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member")

TOOLS = {
    "cmakelint": {
        "config": real_config_flag("//config:config_cmakelint"),
        "engine": "split",
        "kind": "executable",
        "resources": "light",
        "shard": "cmake",
    },
    "gersemi": {
        "config": real_config_flag("//config:config_gersemi"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "cmake",
    },
}

SHARD_SPECS = {
    "real_cmake_format": {
        "capability": "format",
        "doc": "Additive CMake format family aspect (gersemi).",
        "shard": "cmake",
    },
    "real_cmake_lint": {
        "capability": "lint",
        "doc": "Additive CMake lint family aspect (cmakelint).",
        "shard": "cmake",
    },
}

HOOK_ORDER = []

HOOKS = {}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
)

MEMBER = real_member(_CFG)

real_cmake_format_aspect = real_make_aspect(_CFG, "real_cmake_format")

real_cmake_lint_aspect = real_make_aspect(_CFG, "real_cmake_lint")
