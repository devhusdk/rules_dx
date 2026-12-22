"""Swift real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "swift_format": {
        "config": real_config_flag("//config:config_swift_format"),
        "engine": "split",
        "kind": "setting",
        "resources": "tiny",
        "shard": "swift",
        "target_tool": real_target_tool("swift_library, swift_binary or swift_test", "@rules_dx//swift:defs.bzl", "@rules_dx//config:tool_swift_format_fallback"),
    },
    "swift_lint": {
        "config": real_config_flag("//config:config_swift_lint"),
        "engine": "split",
        "kind": "setting",
        "resources": "tiny",
        "shard": "swift",
        "target_tool": real_target_tool("swift_library, swift_binary or swift_test", "@rules_dx//swift:defs.bzl", "@rules_dx//config:tool_swift_lint_fallback"),
    },
    "swiftc": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "swift",
        "split_typecheck": True,
    },
    "swiftlint": {
        "config": real_config_flag("//config:config_swiftlint"),
        "engine": "split",
        "kind": "file",
        "resources": "tiny",
        "shard": "swift",
    },
}

SHARD_SPECS = {
    "real_swift_format": {
        "capability": "format",
        "doc": "Additive Swift format family aspect (swift-format).",
        "shard": "swift",
    },
    "real_swift_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Swift typecheck family aspect (swiftc -typecheck replay of the compile action).",
        "requires": [compile_check_aspect],
        "shard": "swift",
    },
    "real_swift_lint": {
        "capability": "lint",
        "doc": "Additive Swift lint family aspect (swift-lint, SwiftLint).",
        "shard": "swift",
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = ["swiftc"],
    context_hooks = {"swiftc": compile_check_hook("swiftc")},
)

MEMBER = real_member(_CFG)

real_swift_format_aspect = real_make_aspect(_CFG, "real_swift_format")

real_swift_lint_aspect = real_make_aspect(_CFG, "real_swift_lint")

real_swift_typecheck_aspect = real_make_aspect(_CFG, "real_swift_typecheck")
