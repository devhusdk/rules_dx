"""Lua real quality aspects."""

load("//core/quality:family_hooks.bzl", "stage")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//lua/private:lua.bzl", "prefer_own_modules")
load("//lua/private:providers.bzl", "LuaEntryInfo", "LuaInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance"])

TOOLS = {
    "luals": {
        "fallback": "@rules_dx//config:tool_luals_default",
        "kind": "setting",
        "resources": "medium",
    },
    "selene": {
        "kind": "executable",
        "resources": "tiny",
    },
    "stylua": {
        "kind": "file",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_lua_lint": {
        "extra_attrs": {
            "_selene_busted_std": attr.label(default = "//lua/private/quality:lua54_busted.yml", allow_single_file = True, doc = "The std selene reads for busted spec files unless the user ships one."),
            "_selene_std": attr.label(default = "//lua/private/quality:lua54.yml", allow_single_file = True, doc = "The Lua 5.4 std selene reads unless the user ships one."),
        },
    },
    "real_lua_typecheck": {
        "extra_attrs": {
            "_busted_types": helper_attr("busted_types", doc = "Type definitions luals reads for busted spec files."),
        },
    },
}

def _has_specs(shared):
    return any([f.path.endswith("_spec.lua") for f in shared.path_to_file.values()])

def _luals_hook(target, ctx, _resolved, _capability, _what, shared):
    owned_paths = {f.path: True for f in shared.path_to_file.values()}
    info = target[LuaInfo] if LuaInfo in target else target[LuaEntryInfo]
    tool_files = []
    inputs = []
    seen_modules = {}
    if _has_specs(shared):
        for definition in helper_target(ctx.attr._busted_types).files.to_list():
            path = definition.path.split("/library/", 1)[1]
            seen_modules[path.removesuffix(".lua").replace("/", ".")] = True
            stage(tool_files, inputs, "dx-luals/mod/" + path, definition)
    for (module, module_file) in sorted(prefer_own_modules(info.modules.to_list(), target.label.repo_name), key = lambda m: m[0]):
        if module_file.path not in owned_paths and module not in seen_modules:
            seen_modules[module] = True
            stage(tool_files, inputs, "dx-luals/mod/" + module.replace(".", "/") + ".lua", module_file)
    return real_context(tool_files = tool_files, inputs = inputs)

def _selene_hook(_target, ctx, _resolved, _capability, _what, shared):
    tool_files = []
    inputs = []
    std = ctx.file._selene_busted_std if _has_specs(shared) else ctx.file._selene_std
    stage(tool_files, inputs, "dx-selene/lua54.yml", std)
    return real_context(tool_files = tool_files, inputs = inputs)

HOOK_ORDER = ["luals", "selene"]

HOOKS = {"luals": _luals_hook, "selene": _selene_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "lua",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_lua_typecheck_aspect = real_make_aspect(_CFG, "real_lua_typecheck")

real_lua_lint_aspect = real_make_aspect(_CFG, "real_lua_lint")

real_lua_format_aspect = real_make_aspect(_CFG, "real_lua_format")
