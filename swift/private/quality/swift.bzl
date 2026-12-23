"""Swift real quality aspects."""

load("//core/quality:compile_check.bzl", "COMPILE_CHECK_MNEMONICS", "compile_check_aspect", "compile_check_hook")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member", "real_target_tool")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "swift_format": {
        "kind": "setting",
        "resources": "tiny",
        "target_tool": real_target_tool("swift_library, swift_binary or swift_test", "@rules_dx//swift:defs.bzl", "@rules_dx//config:tool_swift_format_fallback"),
    },
    "swift_lint": {
        "kind": "setting",
        "resources": "tiny",
        "target_tool": real_target_tool("swift_library, swift_binary or swift_test", "@rules_dx//swift:defs.bzl", "@rules_dx//config:tool_swift_lint_fallback"),
    },
    "swiftc": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "swiftlint": {
        "kind": "file",
        "resources": "tiny",
    },
}

SHARD_SPECS = {
    "real_swift_typecheck": {
        "doc": "Additive Swift typecheck family aspect (swiftc -typecheck replay of the compile action).",
        "replayed_mnemonics": COMPILE_CHECK_MNEMONICS,
        "requires": [compile_check_aspect],
    },
}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "swift",
    hook_order = ["swiftc"],
    context_hooks = {"swiftc": compile_check_hook("swiftc")},
)

MEMBER = real_member(_CFG)

real_swift_format_aspect = real_make_aspect(_CFG, "real_swift_format")

real_swift_lint_aspect = real_make_aspect(_CFG, "real_swift_lint")

real_swift_typecheck_aspect = real_make_aspect(_CFG, "real_swift_typecheck")
