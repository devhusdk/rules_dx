"""Shell real quality aspects."""

load("@rules_shell//shell:sh_binary_info.bzl", "ShBinaryInfo")
load("@rules_shell//shell:sh_info.bzl", "ShInfo")
load("//core/quality:families/shell_tools_member.bzl", "TOOLS")
load("//core/quality:family_hooks.bzl", "upstream_files")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

visibility("public")

_SCRIPT_SPECS = [("shell", "")]

def _shell_sources(target, ctx):
    """Recognizes a plain shell target or a bats_test; a shell target can list a file without an extension, which the action settles by its shebang."""
    if ShBinaryInfo not in target and ShInfo not in target and ctx.rule.kind != "bats_test":
        return None
    srcs = getattr(ctx.rule.files, "srcs", None)
    return None if srcs == None else upstream_files(srcs, "shell", _SCRIPT_SPECS)

RECOGNIZER = _shell_sources

def _sourced_files(dep):
    """Returns the files a script can source from one dependency, without the programs in its runfiles."""
    if ShInfo not in dep:
        return dep[DefaultInfo].files
    return depset([file for file in dep[DefaultInfo].default_runfiles.files.to_list() if file.is_source or file.extension in ["bash", "sh"]])

def _shellcheck_hook(_target, ctx, _resolved, _capability, _what, _shared):
    deps = getattr(ctx.rule.attr, "deps", []) + getattr(ctx.rule.attr, "data", [])
    return real_context(resolve_lists = [real_resolve_list(depset(transitive = [_sourced_files(dep) for dep in deps]))])

_CFG = real_config(
    tools = TOOLS,
    shard = "shell",
    hook_order = ["shellcheck"],
    context_hooks = {"shellcheck": _shellcheck_hook},
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_shell_format_aspect = real_make_aspect(_CFG, "real_shell_format")

real_shell_lint_aspect = real_make_aspect(_CFG, "real_shell_lint")
