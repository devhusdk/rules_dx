"""Lua documentation shard aspect."""

load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//lua/private:providers.bzl", _LuaInfo = "LuaInfo")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups")
load("//tools/docs/lua:shard.bzl", "lua_shard_action")

visibility(["//core/quality/testdata", "//lua/private"])

LUA_DOCS_ATTRS = DOCS_ATTRS

def _lua_docs_shard(target, ctx):
    if _LuaInfo not in target or DocsShardInfo in target:
        return None
    if ctx.rule.kind.endswith("_test") or ctx.rule.kind.endswith("_binary"):
        return None
    own = [f for f in getattr(ctx.rule.files, "srcs", []) if f.extension == "lua"]
    modules = [(name, f) for name, f in target[_LuaInfo].modules.to_list() if f in own]
    if not modules:
        return None
    return lua_shard_action(ctx, modules, docs_package(ctx), "_dx_docs/" + ctx.label.name, helper_target(ctx.attr._lua_runner).files_to_run, helper_target(ctx.attr._lua_ldoc_main).files.to_list()[0], helper_target(ctx.attr._lua_ldoc).files, helper_target(ctx.attr._lua_pl_init).files.to_list()[0], helper_target(ctx.attr._lua_penlight).files, ctx.file._lua_filter, helper_target(ctx.attr._lua_extract).files_to_run)

def _real_lua_docs_aspect_impl(target, ctx):
    action = _lua_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_lua_docs_aspect = aspect(
    implementation = _real_lua_docs_aspect_impl,
    doc = "Puts the Lua docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("lua"),
    attrs = {
        "_lua_extract": helper_attr("lua_extract"),
        "_lua_filter": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/lua:dx_ldoc_json.lua"),
        ),
        "_lua_ldoc": helper_attr("ldoc_files"),
        "_lua_ldoc_main": helper_attr("ldoc_script"),
        "_lua_penlight": helper_attr("penlight_files"),
        "_lua_pl_init": helper_attr("penlight_init"),
        "_lua_runner": helper_attr("ldoc_runner"),
    },
    fragments = ["cpp"],
)

lua_library_docs = docs_rule(real_lua_docs_aspect)
