"""The check rules of the lua_* macros."""

load("//core/quality:checks.bzl", "dx_check_aspect", "dx_check_rule")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER")
load(":lua.bzl", _LUA_MEMBER = "MEMBER")

visibility(["//core/quality", "//lua/private"])

LUA_MEMBERS = [_LUA_MEMBER, _TEXT_MEMBER]

_lua_format_aspect = dx_check_aspect("format", LUA_MEMBERS)
_lua_lint_aspect = dx_check_aspect("lint", LUA_MEMBERS)
_lua_typecheck_aspect = dx_check_aspect("typecheck", LUA_MEMBERS)

_lua_format_check = dx_check_rule("format", _lua_format_aspect)
_lua_lint_check = dx_check_rule("lint", _lua_lint_aspect)
_lua_typecheck_check = dx_check_rule("typecheck", _lua_typecheck_aspect)

LUA_CHECKS = {
    "format": _lua_format_check,
    "lint": _lua_lint_check,
    "typecheck": _lua_typecheck_check,
}
