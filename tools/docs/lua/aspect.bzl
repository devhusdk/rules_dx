"""Lua documentation shard aspect."""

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
    if not own:
        return None
    return lua_shard_action(ctx, own, docs_package(ctx), "_dx_docs/" + ctx.label.name, ctx.executable._lua_runner, ctx.file._lua_ldoc_main, ctx.attr._lua_ldoc[DefaultInfo].files, ctx.file._lua_pl_init, ctx.attr._lua_penlight[DefaultInfo].files, ctx.file._lua_filter, ctx.executable._lua_extract)

def _real_lua_docs_aspect_impl(target, ctx):
    action = _lua_docs_shard(target, ctx)
    return docs_shard_groups(ctx, action.shard, groups = action.groups) if action else []

real_lua_docs_aspect = aspect(
    implementation = _real_lua_docs_aspect_impl,
    doc = "Puts the Lua docs shard of a target in dx_results and dx_docs_shards.",
    propagation_predicate = language_helper_admits("lua"),
    attrs = {
        "_lua_extract": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:lua_extract"),
            executable = True,
        ),
        "_lua_filter": attr.label(
            allow_single_file = True,
            default = Label("//tools/docs/lua:dx_ldoc_json.lua"),
        ),
        "_lua_ldoc": attr.label(
            cfg = "exec",
            default = Label("@dx_ldoc//:sources"),
        ),
        "_lua_ldoc_main": attr.label(
            allow_single_file = True,
            cfg = "exec",
            default = Label("@dx_ldoc//:ldoc.lua"),
        ),
        "_lua_penlight": attr.label(
            cfg = "exec",
            default = Label("@dx_penlight//:sources"),
        ),
        "_lua_pl_init": attr.label(
            allow_single_file = True,
            cfg = "exec",
            default = Label("@dx_penlight//:lua/pl/init.lua"),
        ),
        "_lua_runner": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//:ldoc_main"),
            executable = True,
        ),
    },
    fragments = ["cpp"],
)

lua_library_docs = docs_rule(real_lua_docs_aspect)
