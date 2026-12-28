"""Elixir rules: applications, tests, benchmarks and escripts."""

load("//core:entry.bzl", "dx_infer_main", "dx_main_candidates", "dx_require_srcs")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:platform_key.bzl", "only_on")
load("//core:rlocation.bzl", "runfiles_path")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_declare_library", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_run_environment", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_split_output_kwargs", "dx_upstream_tags", "dx_without_platform_kwargs", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//elixir/private:fuzz_program.bzl", "beam_fuzz_program", "split_platform_kwargs")
load("//erlang:defs.bzl", "erlang_escript_archive")
load("//erlang/private:beam.bzl", "NIFS_ATTR", "beam_providers")
load("//erlang/private:kwargs.bzl", "beam_app_forward_kwargs", "nif_priv")
load("//erlang/private:providers.bzl", "BeamInfo", "DialyzerPltInfo", "ErlangAppInfo", "ErlangNifInfo", "flat_deps")
load("//tools/docs/beam:aspect.bzl", "BEAM_DOCS_ATTRS", "beam_library_docs")
load(":binary.bzl", _elixir_binary = "elixir_binary")
load(":checks.bzl", "ELIXIR_CHECKS", "ELIXIR_SOURCE_SPECS")
load(":compile.bzl", _elixir_app = "elixir_app")
load(":ex_unit.bzl", _ex_unit_test = "ex_unit_test")
load(":kwargs.bzl", "elixir_app_kwargs", "elixir_cover_opts", "elixir_kwargs", _ELIXIR_COMPATIBLE_WITH = "ELIXIR_COMPATIBLE_WITH")
load(":library.bzl", _elixir_library = "elixir_library")
load(":providers.bzl", "ElixirRunInfo", "ElixirTestInfo")
load(":sources.bzl", "ELIXIR_SOURCE_GLOBS")

visibility("public")

ELIXIR_COMPATIBLE_WITH = _ELIXIR_COMPATIBLE_WITH

elixir_binary = _elixir_binary

def escript_headers(main_module):
    """Returns the escript headers that start one Elixir module in a UTF-8 VM."""
    return ["shebang", '{emu_args, "+fnu -kernel standard_io_encoding unicode -escript main Elixir.' + main_module + '"}']

def elixir_escript_archive(name, main_module, visibility = None, **kwargs):
    """Packs app into an escript archive that runs main/1 of the Elixir module main_module on the resolved OTP runtime."""
    erlang_escript_archive(name = name, headers = escript_headers(main_module), visibility = visibility, **kwargs)

_EXTS = [".ex", ".exs", ".erl", ".hrl"]

def _app_providers(ctx, upstream):
    plts = [dep[DialyzerPltInfo].plt for dep in ctx.attr._dialyzer_plts if DialyzerPltInfo in dep]
    code = [f for dep in ctx.attr._dialyzer_code for f in dep[DefaultInfo].files.to_list()]
    test = [upstream[ElixirTestInfo]] if ElixirTestInfo in upstream else []
    return beam_providers(ctx, upstream, plts, code, plt_apps = ["elixir"] if plts else []) + [upstream[ElixirRunInfo]] + test

_ELIXIR = dx_language_spec(what = "elixir_*", quality_specs = ELIXIR_SOURCE_SPECS, allow_files = _EXTS)

_elixir_app_forward = dx_library_forward_rule(
    _ELIXIR,
    dx_forward_spec(
        extra_providers = _app_providers,
        extra_attrs = BEAM_DOCS_ATTRS | NIFS_ATTR | {
            "_dialyzer_code": attr.label_list(
                cfg = "exec",
                default = ["//elixir/private/tools:dialyzer_code"],
                doc = "The Elixir compiler beams dialyzer loads to read the debug info of Elixir beams.",
            ),
            "_dialyzer_plts": attr.label_list(
                cfg = "exec",
                default = ["//elixir/private/tools:elixir_plt"],
                doc = "The Elixir standard-library PLT dialyzer checks Elixir beams against.",
            ),
        },
        provides = [ErlangAppInfo, BeamInfo, ElixirRunInfo, ErlangNifInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(ErlangAppInfo, "ErlangAppInfo")],
        upstream_providers = [[ErlangAppInfo]],
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

def cover_sources(apps):
    """Returns the app names and checked-in `.ex` paths of the workspace apps a test covers."""
    names = {}
    paths = {}
    for app in apps + flat_deps(apps):
        for f in app[ErlangAppInfo].srcs:
            if f.is_source and f.path.endswith(".ex") and f.owner != None and f.owner.repo_name == "":
                names[app[ErlangAppInfo].app_name] = True
                paths[f.short_path] = True
    return sorted(names.keys()), sorted(paths.keys())

def _ex_unit_test_coverage(ctx, upstream):
    """Returns the coverage providers that cover-compile the apps of one test and write LCOV."""
    script = ctx.file._cover_script
    names, paths = cover_sources(ctx.attr.apps)
    env = {}
    if paths:
        env["DX_ELIXIR_COVER_APPS"] = ",".join(names)
        env["DX_ELIXIR_COVER_SOURCES"] = ",".join(paths)
        env["DX_ELIXIR_COVER_SCRIPT"] = runfiles_path(ctx.workspace_name, script.short_path)
    return struct(
        instrumented = coverage_common.instrumented_files_info(
            ctx,
            source_attributes = ["srcs"],
            dependency_attributes = ["upstream", "apps"],
        ),
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = ctx.runfiles(files = [script]),
    )

_ex_unit_forward_test = dx_executable_forward_rule(
    _ELIXIR,
    "test",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        extra_attrs = dx_lcov_merger_attr() | {
            "apps": attr.label_list(
                doc = "Elixir app targets whose sources feed test coverage.",
                providers = [ErlangAppInfo],
            ),
            "_cover_script": attr.label(default = "//elixir/private/coverage:dx_cover.exs", allow_single_file = True),
        },
        coverage_providers = _ex_unit_test_coverage,
    ),
)

def app_sources(kwargs, glob = None):
    """Returns the source files one elixir_app owns for its attributes."""
    if kwargs.get("srcs") != None:
        return kwargs["srcs"]
    glob = glob if glob != None else native.glob
    return glob(ELIXIR_SOURCE_GLOBS, allow_empty = True)

_OUTPUTS = {"docs": beam_library_docs}

def elixir_app(name, app_name = None, visibility = None, testonly = False, **kwargs):
    """Compiles the Elixir application app_name, by default name."""
    options, kwargs = dx_split_output_kwargs(_OUTPUTS, kwargs)
    kwargs = elixir_kwargs(kwargs)
    kwargs["app_name"] = app_name or name
    tags = kwargs.pop("tags", None)
    nifs = kwargs.pop("nifs", [])
    if nifs or kwargs.get("priv") == None:
        kwargs["priv"] = nif_priv(kwargs, nifs)
        kwargs.pop("extra_priv", None)
    owned = app_sources(kwargs)
    _elixir_app(name = name + "_upstream", testonly = testonly, tags = dx_upstream_tags(tags), **elixir_app_kwargs(dx_without_platform_kwargs(kwargs), owned))
    dx_declare_library(
        _elixir_app_forward,
        name = name,
        checks = ELIXIR_CHECKS,
        outputs = _OUTPUTS,
        upstream = ":" + name + "_upstream",
        srcs = owned,
        visibility = visibility,
        **(beam_app_forward_kwargs(testonly, nifs, tags, kwargs) | options),
    )

def elixir_library(name, **kwargs):
    """Owns the Elixir files of one package that no elixir_app or elixir_test holds, such as mix.exs, for dx format and dx lint. It compiles nothing, so dx typecheck finds nothing in it."""
    dx_declare_checked(_elixir_library, name = name, checks = ELIXIR_CHECKS, **elixir_kwargs(kwargs))

def helper_first(srcs):
    """Returns test srcs with test_helper.exs files required first."""
    if type(srcs) != "list":
        return srcs
    helpers = [src for src in srcs if src.split("/")[-1].split(":")[-1] == "test_helper.exs"]
    return helpers + [src for src in srcs if src not in helpers]

def elixir_test(name, *, srcs = None, visibility = None, **kwargs):
    """Runs ExUnit test scripts against the apps in deps."""
    dx_require_srcs("elixir_test", name, srcs)
    kwargs = elixir_kwargs(kwargs)
    upstream = dict(kwargs, elixir_opts = elixir_cover_opts(kwargs.get("elixir_opts")))
    apps = {"apps": kwargs["deps"]} if kwargs.get("deps") else None
    dx_wrap_test(name, _ex_unit_test, _ex_unit_forward_test, helper_first(srcs), checks = ELIXIR_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = apps, **kwargs)

_elixir_benchmark_lib = dx_private_dep_rule(
    Label("//elixir/private/bench:dx_bench"),
    [ErlangAppInfo, BeamInfo, ErlangNifInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OutputGroupInfo],
    "Provides the dx_bench app elixir_bench links.",
)

def elixir_bench(name, *, srcs, tags = None, deps = None, **kwargs):
    """elixir_test run by dx bench: DxBench.run in srcs runs Benchee and writes dx-bench.json."""
    dx_require_srcs("elixir_bench", name, srcs)
    dx_lib_bench_test(name, _elixir_benchmark_lib, elixir_test, dict(kwargs, srcs = srcs, deps = deps), tags = tags)

def elixir_fuzz_test(name, *, srcs = None, main = None, tags = None, visibility = None, **kwargs):
    """Fuzzes the Elixir harness in main with ex_fuzz under dx fuzz. main is name.exs, else the single src, and calls DxFuzz.fuzz."""
    main = dx_infer_main("elixir_fuzz_test", name, main, srcs, dx_main_candidates(name, ".exs"))
    sources = list(srcs or [])
    if main not in sources:
        sources.append(main)
    deps = kwargs.pop("deps", None) or []
    platform_kwargs, kwargs = split_platform_kwargs(kwargs)
    dx_fuzz_test(
        name,
        elixir_library,
        {"srcs": sources},
        tags = tags,
        visibility = visibility,
        fuzz_rule = beam_fuzz_program,
        fuzz_kwargs = platform_kwargs | {"data": kwargs.get("data") or [], "deps": deps, "script": main},
        compatible_with = only_on([Label("@platforms//os:linux")]),
        **kwargs,
    )
