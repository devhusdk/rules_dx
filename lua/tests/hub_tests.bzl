"""The checks on the rocks hub BUILD file."""

load("//core:pins.bzl", "lock_problems")
load("//core/testing:build_text.bzl", "build_targets", "parse_build")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")
load("//lua/private/lock:hub.bzl", "build_file", "luarocks_problems")

visibility("private")

_NESTED = build_file({
    "deps": ["inspect", "known"],
    "extra": {"lua_modules": {"pkg": "src/pkg.lua", "pkg.sub": "src/pkg/sub.lua"}},
    "name": "pkg",
    "version": "1.0-1",
})

_FLAT = build_file({
    "extra": {"lua_modules": {"known": "known.lua"}},
    "name": "known",
    "version": "1-1",
})

_NATIVE = build_file({
    "extra": {
        "c_modules": {"lfs": {"linux": {"libraries": ["rt"], "sources": ["src/lfs.c"]}}},
        "lua_modules": {},
    },
    "name": "luafilesystem",
    "version": "1-1",
})

def _package(name, modules):
    return {"extra": {"lua_modules": modules}, "name": name, "version": "1-1"}

def _problems(*packages, **overrides):
    lock = {"ecosystem": "luarocks", "packages": list(packages), "schema": 1}
    lock.update(overrides)
    return lock_problems(lock) or luarocks_problems(lock)

def _lock_checks():
    return [
        expect_equal("a lock whose modules end in their paths has no problem", _problems(_package("pkg", {"pkg": "src/pkg.lua", "pkg.sub": "src/pkg/sub.lua"})), []),
        expect_equal("a package without lua_modules fails", _problems({"extra": {}, "name": "pkg", "version": "1-1"}), ["package pkg has no lua_modules object"]),
        expect_equal("a package with empty lua_modules fails", _problems(_package("pkg", {})), ["package pkg has no lua_modules object"]),
        expect_equal("a path that does not end in the module fails", _problems(_package("pkg", {"pkg.sub": "src/sub.lua"})), ['package pkg module pkg.sub has path "src/sub.lua", which does not end in pkg/sub.lua']),
        expect_equal("a path that only ends in the module name fails", _problems(_package("pkg", {"pkg": "src/mypkg.lua"})), ['package pkg module pkg has path "src/mypkg.lua", which does not end in pkg.lua']),
        expect_equal("another ecosystem fails", _problems(_package("pkg", {"pkg": "pkg.lua"}), ecosystem = "npm"), ['has ecosystem "npm", not luarocks']),
    ]

def _target(text, name):
    return build_targets(text)[name]

def _native_checks():
    calls = {call.kwargs.get("name"): call.kind for call in parse_build(_NATIVE).calls if call.kwargs.get("name")}
    return [
        expect_equal("a C module is a library and a Lua target", [calls.get("lfs_cc"), calls.get("lfs_c")], ["cc_library", "lua_c_module"]),
        expect_equal("a package of only C modules has no problem", _problems({"extra": {"c_modules": {"lfs": {}}, "lua_modules": {}}, "name": "lfs", "version": "1-1"}), []),
    ]

def _checks():
    return _lock_checks() + _native_checks() + [
        expect_equal("a package is a lua_library of its name", _target(_NESTED, "pkg").kind, "lua_library"),
        expect_equal("the sources are the module files", _target(_NESTED, "pkg").kwargs["srcs"], ["src/pkg.lua", "src/pkg/sub.lua"]),
        expect_equal("module names start below the source directory", _target(_NESTED, "pkg").kwargs["strip_import_prefix"], "/pkg/src"),
        expect_equal("a dependency is a label of the hub", _target(_NESTED, "pkg").kwargs["deps"], ["//inspect", "//known"]),
        expect_equal("a flat package strips only its own directory", _target(_FLAT, "known").kwargs["strip_import_prefix"], "/known"),
        expect_equal("a package without dependencies has an empty list", _target(_FLAT, "known").kwargs["deps"], []),
        expect_equal("a package is public", _target(_FLAT, "known").kwargs["visibility"], ["//visibility:public"]),
        expect_equal("the load is the lua defs", parse_build(_FLAT).calls[0].args, [str(Label("//lua:defs.bzl")), "lua_library"]),
    ]

lua_hub_tests = load_tests(_checks)
