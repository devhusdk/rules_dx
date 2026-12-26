"""The check rules of the lua_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load("//lua/private:source_specs.bzl", "LUA_SOURCE_SPECS")
load(":lua.bzl", _LUA_MEMBER = "MEMBER")

visibility(["//lua/private"])

_LUA_MEMBERS = [_LUA_MEMBER, _TEXT_MEMBER]

_lua_format_aspect = dx_check_aspect("format", _LUA_MEMBERS, LUA_SOURCE_SPECS)
_lua_lint_aspect = dx_check_aspect("lint", _LUA_MEMBERS, LUA_SOURCE_SPECS)
_lua_typecheck_aspect = dx_check_aspect("typecheck", _LUA_MEMBERS, LUA_SOURCE_SPECS)

_lua_format_check = dx_check_rule("format", _lua_format_aspect)
_lua_lint_check = dx_check_rule("lint", _lua_lint_aspect)
_lua_typecheck_check = dx_check_rule("typecheck", _lua_typecheck_aspect)

LUA_CHECKS = {
    "format": _lua_format_check,
    "lint": _lua_lint_check,
    "typecheck": _lua_typecheck_check,
}
