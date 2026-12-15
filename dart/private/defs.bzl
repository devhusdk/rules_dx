"""Thin Dart wrappers over rules_dart."""

load("@rules_dart//dart:defs.bzl", _dart_binary = "dart_binary", _dart_codegen = "dart_codegen", _dart_js_binary = "dart_js_binary", _dart_library = "dart_library", _dart_package_metadata = "dart_package_metadata", _dart_test = "dart_test", _dart_wasm_binary = "dart_wasm_binary")
load("@rules_dart//dart:providers.bzl", "DartAnalyzableInfo", "DartCompileInfo", "DartInfo")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:platform_key.bzl", "strip_exe")
load("//core:platform_support.bzl", "compatible_with")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_upstream", "dx_upstream_tags", "dx_without_warnings_attr", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo", "QualityToolsInfo")
load("//dart/private:dart_config.bzl", _dart_config = "dart_config")
load("//dart/private:platforms.bzl", DART_SUPPORT = "PLATFORM_SUPPORT")

dart_config = _dart_config

DART_SOURCE_SPECS = [("dart", "dart")]

DART_SOURCE_EXTS = [".dart"]

DART_COMPATIBLE_WITH = compatible_with(DART_SUPPORT)

DART_QUALITY_TOOLS = {"dart": Label("//dart/private/tools:dart")}

_DART = dx_language_spec(what = "dart_*", quality_specs = DART_SOURCE_SPECS, allow_files = DART_SOURCE_EXTS, quality_tools = DART_QUALITY_TOOLS)

_dart_library_forward = dx_library_forward_rule(
    _DART,
    dx_forward_spec(
        provides = [DartInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, QualityToolsInfo],
        required_providers = [(DartInfo, "DartInfo")],
        upstream_providers = [[DartInfo]],
        runtime = "besteffort",
    ),
)

def _dart_launcher_config(ctx):
    """Links the upstream launcher configuration beside the forwarder's link, which the launcher reads before following the link."""
    upstream = dx_upstream(ctx)
    exe = upstream[DefaultInfo].files_to_run.executable

    # A binary compiled to `exe` (the default) runs as itself, with no
    # launcher and so no configuration: skip flattening its runfiles.
    if DartCompileInfo in upstream and upstream[DartCompileInfo].executable == exe:
        return None

    # rules_dart exposes no other handle on the configuration, so a launched
    # binary or a test still searches its runfiles for it.
    stem = strip_exe(exe.short_path)
    configs = [f for f in upstream[DefaultInfo].default_runfiles.files.to_list() if f.short_path == stem + ".launcher.json"]
    if not configs:
        return None
    config = ctx.actions.declare_file(ctx.label.name + ".launcher.json")
    ctx.actions.symlink(output = config, target_file = configs[0])
    return ctx.runfiles(files = [config])

_dart_binary_forward = dx_executable_forward_rule(
    _DART,
    "executable",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES + [DartAnalyzableInfo, DartCompileInfo, QualityToolsInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo"), (DartCompileInfo, "DartCompileInfo")],
        upstream_providers = [[DartAnalyzableInfo, DartCompileInfo]],
        coverage_runfiles = _dart_launcher_config,
    ),
)

_dart_web_forward = dx_library_forward_rule(
    _DART,
    dx_forward_spec(
        provides = [DartAnalyzableInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, QualityToolsInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo")],
        upstream_providers = [[DartAnalyzableInfo]],
        runtime = "besteffort",
    ),
)

_dart_forward_test = dx_executable_forward_rule(
    _DART,
    "test",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES + [DartAnalyzableInfo, QualityToolsInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo")],
        upstream_providers = [[DartAnalyzableInfo]],
        extra_attrs = dx_lcov_merger_attr(),
        coverage_runfiles = _dart_launcher_config,
    ),
)

dart_codegen = _dart_codegen

dart_package_metadata = _dart_package_metadata

def dart_library(name, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over dart_library."""
    kwargs = dx_without_warnings_attr(kwargs)
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    dx_wrap(name, _dart_library, _dart_library_forward, srcs or [], visibility = visibility, **kwargs)

def dart_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over dart_binary. main is name.dart, then bin/name.dart, else the single src."""
    kwargs = dx_without_warnings_attr(kwargs)
    main = dx_infer_main("dart_binary", name, main, srcs, dx_main_candidates(name, ".dart", ["bin"]))
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    dx_wrap_binary(name, _dart_binary, _dart_binary_forward, srcs, visibility = visibility, upstream_kwargs = dict(kwargs, main = main), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def _dart_web_binary(kind, upstream_rule, name, main, srcs, visibility, kwargs):
    kwargs = dx_without_warnings_attr(kwargs)
    main = dx_infer_main(kind, name, main, srcs, dx_main_candidates(name, ".dart", ["bin"]))
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    dx_wrap_binary(name, upstream_rule, _dart_web_forward, srcs, visibility = visibility, upstream_kwargs = dict(kwargs, main = main), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def dart_js_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over dart_js_binary. main is inferred as for dart_binary."""
    _dart_web_binary("dart_js_binary", _dart_js_binary, name, main, srcs, visibility, kwargs)

def dart_wasm_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over dart_wasm_binary. main is inferred as for dart_binary."""
    _dart_web_binary("dart_wasm_binary", _dart_wasm_binary, name, main, srcs, visibility, kwargs)

def dart_test(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over dart_test. main is name.dart, then test/name.dart, else the single src."""
    kwargs = dx_without_warnings_attr(kwargs)
    main = dx_infer_main("dart_test", name, main, srcs, dx_main_candidates(name, ".dart", ["test"]))
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    dx_wrap_test(name, _dart_test, _dart_forward_test, srcs, visibility = visibility, upstream_kwargs = dict(kwargs, main = main), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

_dart_benchmark_lib = dx_private_dep_rule(
    Label("//dart/private/bench"),
    [DartInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, QualityToolsInfo, OutputGroupInfo],
    "Provides the dx_bench package dart_bench links.",
)

def dart_bench(name, *, srcs = None, main = None, deps = None, tags = None, **kwargs):
    """A dart_test run by dx bench: `main` calls runBenchmarks from package:dx_bench with BenchmarkBase objects."""
    _dart_benchmark_lib(
        name = name + "_dx_bench",
        testonly = True,
        tags = dx_upstream_tags(tags),
        visibility = ["//visibility:private"],
    )
    dart_test(
        name = name,
        main = main,
        srcs = srcs,
        deps = (deps or []) + [":" + name + "_dx_bench"],
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs)
    )
