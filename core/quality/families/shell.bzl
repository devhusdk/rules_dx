"""Shell real quality aspects."""

load("@rules_shell//shell:sh_binary_info.bzl", "ShBinaryInfo")
load("@rules_shell//shell:sh_info.bzl", "ShInfo")
load("//core/quality:family_hooks.bzl", "upstream_files")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member")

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

_SCRIPT_SPECS = [("shell", "")]

def _shell_sources(target, ctx):
    """Recognizes a plain shell target; the script of a sh_binary or sh_test, unlike the files of a sh_library, can be one without an extension, which the action settles by its shebang."""
    if ShBinaryInfo not in target and ShInfo not in target:
        return None
    srcs = getattr(ctx.rule.files, "srcs", None)
    return None if srcs == None else upstream_files(srcs, "shell", _SCRIPT_SPECS if ShBinaryInfo in target else None)

RECOGNIZER = _shell_sources

_CFG = real_config(
    tools = TOOLS,
    shard = "shell",
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_shell_format_aspect = real_make_aspect(_CFG, "real_shell_format")

real_shell_lint_aspect = real_make_aspect(_CFG, "real_shell_lint")
