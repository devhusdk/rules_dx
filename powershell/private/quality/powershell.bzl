"""PowerShell real quality aspects."""

load("@rules_powershell//powershell:defs.bzl", "PwshInfo")
load("//core/quality:pipeline.bzl", "real_request_tool_env")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member", "real_resolve_list")

TOOLS = {
    "psscriptanalyzer": {
        "config": real_config_flag("//config:config_psscriptanalyzer"),
        "env": [["DOTNET_CLI_TELEMETRY_OPTOUT", "1"], ["POWERSHELL_TELEMETRY_OPTOUT", "1"], ["POWERSHELL_UPDATECHECK", "Off"]],
        "engine": "split",
        "kind": "executable",
        "resources": "light",
        "shard": "powershell",
    },
}

SHARD_SPECS = {
    "real_powershell_format": {
        "capability": "format",
        "doc": "Additive PowerShell format family aspect (PSScriptAnalyzer Invoke-Formatter).",
        "shard": "powershell",
    },
    "real_powershell_lint": {
        "capability": "lint",
        "doc": "Additive PowerShell lint family aspect (PSScriptAnalyzer).",
        "shard": "powershell",
    },
}

_EXTENSIONS = ["ps1", "psd1", "psm1"]

# The analyzer reads this list from its scratch, relative to its working directory.
_MODULE_ROOTS_REL = "dx-psscriptanalyzer/module-roots.txt"

def _workspace_path(f):
    """The scratch path of one PowerShell file, or None for other files, the pwsh runtime and paths outside the workspace."""
    if f.extension not in _EXTENSIONS:
        return None
    ws_path = f.short_path
    if ws_path.startswith("../"):
        if "_toolchains__" in ws_path.split("/")[1]:
            return None
        ws_path = "external/" + ws_path[3:]
    if ".." in ws_path.split("/"):
        return None
    return ws_path

def _resolve_line(f):
    ws_path = _workspace_path(f)
    if ws_path == None:
        return None
    return ws_path + "\t" + f.path

def _module_root(f):
    """The directory holding a module's own directory, which goes on PSModulePath so Import-Module finds the module by name."""
    ws_path = _workspace_path(f)
    if ws_path == None or f.extension == "ps1":
        return None
    return ws_path.rpartition("/")[0].rpartition("/")[0] or "."

def _hook(target, ctx, _resolved, capability, _what, _shared):
    # The upstream runfiles reach modules a binary only lists in data, which
    # PwshInfo leaves out. They also hold the whole pwsh runtime, so they stay a
    # depset: the runner and the roots list drop what is not a PowerShell file.
    transitive = [target[DefaultInfo].files]
    upstream = getattr(ctx.rule.attr, "upstream", None)
    if type(upstream) == "Target" and PwshInfo in upstream:
        transitive.append(upstream[DefaultInfo].default_runfiles.files)
    files = depset(transitive = transitive)
    roots = ctx.actions.declare_file(target.label.name + "-real-" + capability + "-powershell-module-roots.txt")
    args = ctx.actions.args()
    args.set_param_file_format("multiline")
    args.add_all(files, map_each = _module_root, expand_directories = False, uniquify = True)
    ctx.actions.write(roots, args)
    return real_context(
        resolve_lists = [real_resolve_list(files, map_each = _resolve_line)],
        tool_files = [(_MODULE_ROOTS_REL, roots)],
        inputs = [roots],
        env = [real_request_tool_env("DX_PWSH_MODULE_ROOTS_FILE", _MODULE_ROOTS_REL)],
    )

HOOK_ORDER = ["psscriptanalyzer"]

HOOKS = {"psscriptanalyzer": _hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_powershell_format_aspect = real_make_aspect(_CFG, "real_powershell_format")

real_powershell_lint_aspect = real_make_aspect(_CFG, "real_powershell_lint")
