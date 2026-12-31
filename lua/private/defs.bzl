"""Thin dx wrappers over the core Lua rules."""

load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:platform_key.bzl", "except_on", "strip_exe")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_upstream", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//lua/private:lua.bzl", "lua_executable_name", "write_entry", _core_lua_binary = "lua_binary", _core_lua_library = "lua_library", _core_lua_test = "lua_test")
load("//lua/private:providers.bzl", "LUA_COVERAGE_MODULE", "LUA_ENTRY_SUFFIX", "LUA_INTERPRETER_SUFFIX", "LuaEntryInfo", "LuaInfo")
load("//lua/private:source_specs.bzl", "LUA_SOURCE_SPECS")
load("//lua/private/quality:checks.bzl", "LUA_CHECKS")
load("//tools/docs/lua:aspect.bzl", "LUA_DOCS_ATTRS", "lua_library_docs")

visibility(["//lua", "//lua/tests"])

_BUSTED_RUNNER = Label("//lua/private/busted:dx_busted.lua")

def _upstream_file(ctx, suffix):
    files = dx_upstream(ctx)[DefaultInfo].files.to_list()
    return [f for f in files if strip_exe(f.basename).endswith(suffix)][0]

def _interpreter_link(ctx):
    upstream = _upstream_file(ctx, LUA_INTERPRETER_SUFFIX)
    name = lua_executable_name(ctx.label.name + LUA_INTERPRETER_SUFFIX, upstream.basename)
    link = ctx.actions.declare_file(name)
    ctx.actions.symlink(output = link, target_file = upstream, is_executable = True)
    return link

def _entry_runfiles(ctx):
    link = ctx.actions.declare_file(ctx.label.name + LUA_ENTRY_SUFFIX)
    ctx.actions.symlink(output = link, target_file = _upstream_file(ctx, LUA_ENTRY_SUFFIX))
    return ctx.runfiles(files = [link, _interpreter_link(ctx)])

def _test_entry_runfiles(ctx):
    if not ctx.configuration.coverage_enabled:
        return _entry_runfiles(ctx)
    upstream = dx_upstream(ctx)[LuaEntryInfo]
    coverage = ctx.attr._lua_coverage[LuaInfo]
    modules = depset(transitive = [upstream.modules, coverage.modules])
    if LUA_COVERAGE_MODULE not in [name for name, _ in coverage.modules.to_list()]:
        fail("%s: %s provides no %s module" % (ctx.label, ctx.attr._lua_coverage.label, LUA_COVERAGE_MODULE))
    entry = ctx.actions.declare_file(ctx.label.name + LUA_ENTRY_SUFFIX)
    write_entry(ctx, entry, upstream.main, upstream.source_repo, modules)
    return ctx.runfiles(files = [entry, _interpreter_link(ctx)]).merge(coverage.runfiles)

_LUA = dx_language_spec(what = "lua_*", quality_specs = LUA_SOURCE_SPECS, allow_files = [".lua"])

_lua_library_forward = dx_library_forward_rule(
    _LUA,
    dx_forward_spec(
        provides = [LuaInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(LuaInfo, "LuaInfo")],
        upstream_providers = [[LuaInfo]],
        extra_attrs = LUA_DOCS_ATTRS,
        runtime = "mandatory",
    ),
)

_LUA_ENTRY = [(LuaEntryInfo, "LuaEntryInfo")]

_lua_binary_forward = dx_executable_forward_rule(
    _LUA,
    "executable",
    dx_forward_spec(
        coverage_runfiles = _entry_runfiles,
        required_providers = _LUA_ENTRY,
        runtime = "mandatory",
    ),
)

_lua_forward_test = dx_executable_forward_rule(
    _LUA,
    "test",
    dx_forward_spec(
        coverage_runfiles = _test_entry_runfiles,
        extra_attrs = dx_lcov_merger_attr() | {
            "_lua_coverage": attr.label(
                default = Label("//lua/private/coverage:libs"),
                providers = [LuaInfo],
                doc = "luacov, its LCOV reporter and the dx_coverage hook, empty outside bazel coverage.",
            ),
        },
        required_providers = _LUA_ENTRY,
        runtime = "mandatory",
    ),
)

def lua_library(name, srcs = None, visibility = None, **kwargs):
    """Lua modules other Lua targets can require."""
    dx_wrap(name, _core_lua_library, _lua_library_forward, srcs or [], checks = LUA_CHECKS, outputs = {"docs": lua_library_docs}, visibility = visibility, **kwargs)

def lua_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """A Lua program that bazel run starts through the shared launcher. main is name.lua, else the single src."""
    main = dx_infer_main("lua_binary", name, main, srcs, dx_main_candidates(name, ".lua"))
    dx_wrap_binary(name, _core_lua_binary, _lua_binary_forward, srcs or [], checks = LUA_CHECKS, visibility = visibility, upstream_kwargs = dict(kwargs, main = main), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def lua_test(name, *, srcs = None, main = None, args = None, visibility = None, **kwargs):
    """A Lua test; it passes when main returns or calls os.exit(0). main is name.lua, else the single src; without main, a *_spec.lua runs through busted."""
    inferred = dx_infer_main("lua_test", name, main, srcs, dx_main_candidates(name, ".lua"))
    owned = srcs or []
    quality_srcs = dx_entry_quality_srcs(inferred, srcs)
    if main == None and str(inferred).endswith("_spec.lua"):
        owned = list(owned)
        if inferred not in owned:
            owned.append(inferred)
        args = ["$(rootpath %s)" % inferred] + (args or [])
        quality_srcs = owned
        inferred = _BUSTED_RUNNER
    dx_wrap_test(name, _core_lua_test, _lua_forward_test, owned, checks = LUA_CHECKS, visibility = visibility, upstream_kwargs = dict(kwargs, main = inferred), quality_srcs = quality_srcs, args = args, **kwargs)

def lua_fuzz_test(name, *, srcs = None, main = None, deps = None, visibility = None, tags = None, **kwargs):
    """A luzer fuzz binary plus a runner for dx fuzz. main is name.lua, else the single src, and calls require("luzer").Fuzz."""
    main = dx_infer_main("lua_fuzz_test", name, main, srcs, dx_main_candidates(name, ".lua"))
    compatible_with = except_on([Label("@platforms//os:windows")])
    dx_fuzz_test(
        name,
        lua_binary,
        {"srcs": srcs, "main": main, "deps": (deps or []) + [Label("//lua/private/fuzz:luzer")], "target_compatible_with": compatible_with},
        tags = tags,
        visibility = visibility,
        fuzz_rule = _lua_binary_forward,
        fuzz_kwargs = {"upstream": ":" + name + "_bin_upstream", "srcs": dx_entry_quality_srcs(main, srcs)},
        compatible_with = compatible_with,
        **kwargs,
    )

_lua_runner_lib = dx_private_dep_rule(
    Label("//lua/private:bench"),
    [LuaInfo, DefaultInfo, InstrumentedFilesInfo, OutputGroupInfo, QualitySourcesInfo],
    "Provides the dx_bench module lua_bench requires.",
)

def lua_bench(name, *, srcs = None, main = None, deps = None, tags = None, **kwargs):
    """A lua_test run by dx bench: main calls require("dx_bench").run({{name, fn}, ...}), which times each function with os.clock and writes dx-bench.json."""
    main = dx_infer_main("lua_bench", name, main, srcs, dx_main_candidates(name, ".lua"))
    dx_lib_bench_test(name, _lua_runner_lib, lua_test, dict(kwargs, srcs = srcs, main = main, deps = deps), tags = tags)
