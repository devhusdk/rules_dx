"""Pkl real quality aspects."""

load("//core/quality:family_hooks.bzl", "default_files_hook")
load("//core/quality:quality_tool.bzl", "quality_tool_binary")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")

visibility("public")

PklLspToolInfo = provider(
    doc = "The java launcher and the server jar of a bundled JVM language server.",
    fields = {
        "jar": "File: the language server jar.",
        "java": "File: the java launcher inside the selected JDK.",
        "natives": "File: a jar of native libraries the server loads as classpath resources.",
    },
)

TOOLS = {
    "pkl": {
        "fallback": "a pkl executable",
        "kind": "file",
        "resources": "medium",
    },
    "pkl_lsp": {
        "kind": "file",
        "resources": "jvm_lint",
    },
}

_FILES_HOOK = default_files_hook(["pkl"], except_capability = "format")

def _pkl_lsp_hook(target, ctx, resolved, capability, what, shared):
    context = _FILES_HOOK(target, ctx, resolved, capability, what, shared)
    tool = quality_tool_binary(ctx.attr._pkl_lsp, "pkl_lsp")
    if DxUnavailableToolInfo in tool:
        return context
    bundle = tool[PklLspToolInfo]
    return real_context(
        resolve_lists = context.resolve_lists,
        options = {"path_tools": [("java", bundle.java), ("pkl-lsp.jar", bundle.jar), ("pkl-lsp-natives.jar", bundle.natives)]},
    )

HOOK_ORDER = ["pkl", "pkl_lsp"]

HOOKS = {"pkl": _FILES_HOOK, "pkl_lsp": _pkl_lsp_hook}

_CFG = real_config(
    tools = TOOLS,
    shard = "pkl",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG, ["real_pkl_format", "real_pkl_typecheck"])

PKL_LSP_MEMBER = real_member(_CFG, ["real_pkl_lint"])

real_pkl_format_aspect = real_make_aspect(_CFG, "real_pkl_format")

real_pkl_lint_aspect = real_make_aspect(_CFG, "real_pkl_lint")

real_pkl_typecheck_aspect = real_make_aspect(_CFG, "real_pkl_typecheck")
