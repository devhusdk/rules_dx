"""Shell quality tools for rules that name the class of their sources."""

load("@rules_shell//shell:sh_info.bzl", "ShInfo")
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

def _sourced_files(dep):
    """Returns the files a script can source from one dependency, without the programs in its runfiles."""
    if ShInfo not in dep:
        return dep[DefaultInfo].files
    return depset([file for file in dep[DefaultInfo].default_runfiles.files.to_list() if file.is_source or file.extension in ["bash", "sh"]])

def _shellcheck_hook(_target, ctx, _resolved, _capability, _what, _shared):
    deps = getattr(ctx.rule.attr, "deps", []) + getattr(ctx.rule.attr, "data", [])
    return real_context(resolve_lists = [real_resolve_list(depset(transitive = [_sourced_files(dep) for dep in deps]))])

HOOK_ORDER = ["shellcheck"]

HOOKS = {"shellcheck": _shellcheck_hook}

MEMBER = real_member(real_config(
    tools = TOOLS,
    shard = "shell",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
))
