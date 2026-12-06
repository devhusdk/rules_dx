"""Swift real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

TOOLS = {
    "swift_format": {
        "attr": attr.label(default = "//config:tool_swift_format", allow_files = True, cfg = "exec"),
        "engine": "split",
        "kind": "setting",
        "resources": "light",
        "shard": "swift",
        "target_tool": True,
    },
    "swift_lint": {
        "attr": attr.label(default = "//config:tool_swift_lint", allow_files = True, cfg = "exec"),
        "engine": "split",
        "kind": "setting",
        "resources": "light",
        "shard": "swift",
        "target_tool": True,
    },
    "swiftlint": {
        "attr": attr.label(default = "//config:tool_swiftlint", allow_single_file = True, cfg = "exec"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "swift",
    },
    "swiftc": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "swift",
        "split_typecheck": True,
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
        "doc": "Additive Swift lint family aspect (swift-lint, swiftlint).",
        "shard": "swift",
    },
}

HOOK_ORDER = []

HOOKS = {}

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
