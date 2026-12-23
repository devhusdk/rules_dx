"""Public Lua API."""

load(
    "//lua/private:defs.bzl",
    _lua_bench = "lua_bench",
    _lua_binary = "lua_binary",
    _lua_library = "lua_library",
    _lua_test = "lua_test",
)
load("//tools/docs/lua:defs.bzl", _lua_doc_shard = "lua_doc_shard")

lua_library = _lua_library
lua_binary = _lua_binary
lua_test = _lua_test
lua_bench = _lua_bench
lua_doc_shard = _lua_doc_shard
