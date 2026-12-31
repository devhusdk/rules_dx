"""Providers of the Lua core rules."""

visibility(["//lua/private/quality", "//lua/tests", "//tools/docs/lua"])

LuaInfo = provider(
    doc = "Lua modules a target makes loadable through require.",
    fields = {
        "modules": "Depset of (module name, File) tuples, this target and its deps.",
        "native": "Depset of (module name, CcInfo) tuples of the C modules this target and its deps link.",
        "runfiles": "Runfiles the modules need at run time: sources, data and the runfiles of deps.",
    },
)

LuaEntryInfo = provider(
    doc = "Entry data of one Lua executable, for a wrapper that writes its own entry file.",
    fields = {
        "main": "Canonical rlocation of the main chunk.",
        "source_repo": "Canonical name of the repository that owns the executable, empty for the main repository.",
        "modules": "Depset of (module name, File) tuples the executable can require.",
    },
)

LUA_ENTRY_SUFFIX = ".luaentry"
LUA_INTERPRETER_SUFFIX = ".lua-interpreter"

LUA_COVERAGE_MODULE = "dx_coverage"
