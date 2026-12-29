"""Shell quality tools for rules that name the class of their sources."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_member", "real_resolve_list")

visibility("public")

TOOLS = {
    "shellcheck": {
        "kind": "file",
        "resources": "tiny",
    },
    "shfmt": {
        "kind": "file",
        "resources": "tiny",
    },
}

def _shellcheck_hook(_target, ctx, _resolved, _capability, _what, _shared):
    deps = getattr(ctx.rule.attr, "deps", [])
    return real_context(resolve_lists = [real_resolve_list(depset(transitive = [dep[DefaultInfo].files for dep in deps]))])

MEMBER = real_member(real_config(
    tools = TOOLS,
    shard = "shell",
    hook_order = ["shellcheck"],
    context_hooks = {"shellcheck": _shellcheck_hook},
))
