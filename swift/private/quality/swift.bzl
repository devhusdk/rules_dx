"""Swift real quality aspects."""

load("//core/quality:carried_tools.bzl", "carried_tools_aspect")
load("//core/quality:compile_check.bzl", "COMPILE_CHECK_MNEMONICS", "compile_check_aspect", "compile_check_hook")
load("//core/quality:family_hooks.bzl", "upstream_files")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member", "real_target_tool")
load("//swift/private:source_specs.bzl", "SWIFT_SOURCE_SPECS")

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

_KINDS = ["swift_binary", "swift_compiler_plugin", "swift_library", "swift_test"]

swift_carried_tools_aspect = carried_tools_aspect([Label("//swift/private:defs.bzl")], TOOLS, _KINDS)

SHARD_SPECS = {
    "real_swift_format": {"capability": "format", "requires": [swift_carried_tools_aspect]},
    "real_swift_lint": {"capability": "lint", "requires": [swift_carried_tools_aspect]},
    "real_swift_typecheck": {
        "doc": "Additive Swift typecheck family aspect (swiftc -typecheck replay of the compile action).",
        "replayed_mnemonics": COMPILE_CHECK_MNEMONICS,
        "requires": [compile_check_aspect],
    },
}

def _swift_sources(_target, ctx):
    """Recognizes a plain target of the swift_* rules that compile."""
    if ctx.rule.kind not in _KINDS:
        return None
    return upstream_files(getattr(ctx.rule.files, "srcs", None), "swift", SWIFT_SOURCE_SPECS)

RECOGNIZER = _swift_sources

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "swift",
    hook_order = ["swiftc"],
    context_hooks = {"swiftc": compile_check_hook("swiftc")},
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_swift_format_aspect = real_make_aspect(_CFG, "real_swift_format")

real_swift_lint_aspect = real_make_aspect(_CFG, "real_swift_lint")

real_swift_typecheck_aspect = real_make_aspect(_CFG, "real_swift_typecheck")
