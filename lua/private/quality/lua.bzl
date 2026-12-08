"""Lua real quality aspects."""

load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")
load("//lua/private:providers.bzl", "LuaInfo")

TOOLS = {
    "luals": {
        "attr": attr.label(default = "//config:tool_luals", allow_files = True, cfg = "exec"),
        "config": real_config_flag("//config:config_luals"),
        "engine": "split",
        "fallback": "=@rules_dx//lua/private/tools:luals",
        "kind": "setting",
        "resources": "heavy",
        "shard": "lua",
        "split_typecheck": True,
    },
    "selene": {
        "attr": attr.label(default = "//config:tool_selene", cfg = "exec", executable = True),
        "config": real_config_flag("//config:config_selene"),
        "engine": "split",
        "kind": "executable",
        "resources": "light",
        "shard": "lua",
    },
    "stylua": {
        "attr": attr.label(default = "//config:tool_stylua", allow_single_file = True, cfg = "exec"),
        "config": real_config_flag("//config:config_stylua"),
        "engine": "split",
        "kind": "file",
        "resources": "light",
        "shard": "lua",
    },
}

SHARD_SPECS = {
    "real_lua_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Lua typecheck family aspect (lua-language-server).",
        "shard": "lua",
    },
    "real_lua_lint": {
        "capability": "lint",
        "doc": "Additive Lua lint family aspect (selene).",
        "extra_attrs": {
            "_selene_std": attr.label(default = "//lua/private/quality:lua54.yml", allow_single_file = True, doc = "The Lua 5.4 std selene reads unless the user ships one."),
        },
        "shard": "lua",
    },
    "real_lua_format": {
        "capability": "format",
        "doc": "Additive Lua format family aspect (stylua).",
        "shard": "lua",
    },
}

def _luals_hook(target, ctx, _resolved, _capability, _what, shared):
    owned_paths = {f.path: True for f in shared.path_to_file.values()}
    infos = [target[LuaInfo]] if LuaInfo in target else [dep[LuaInfo] for dep in getattr(ctx.rule.attr, "deps", []) if LuaInfo in dep]
    tool_files = []
    inputs = []
    seen_modules = {}
    for info in infos:
        for (module, module_file) in sorted(info.modules.to_list(), key = lambda m: m[0]):
            if module_file.path not in owned_paths and module not in seen_modules:
                seen_modules[module] = True
                stage(tool_files, inputs, "dx-luals/mod/" + module.replace(".", "/") + ".lua", module_file)
    return real_context(tool_files = tool_files, inputs = inputs)

def _selene_hook(_target, ctx, _resolved, _capability, _what, _shared):
    tool_files = []
    inputs = []
    stage(tool_files, inputs, "dx-selene/lua54.yml", ctx.file._selene_std)
    return real_context(tool_files = tool_files, inputs = inputs)

HOOK_ORDER = ["luals", "selene"]

HOOKS = {"luals": _luals_hook, "selene": _selene_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_lua_typecheck_aspect = real_make_aspect(_CFG, "real_lua_typecheck")

real_lua_lint_aspect = real_make_aspect(_CFG, "real_lua_lint")

real_lua_format_aspect = real_make_aspect(_CFG, "real_lua_format")
