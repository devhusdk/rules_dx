"""Thin Dart wrappers over rules_dart."""

load("@rules_dart//dart:defs.bzl", _dart_binary = "dart_binary", _dart_codegen = "dart_codegen", _dart_js_binary = "dart_js_binary", _dart_library = "dart_library", _dart_package_metadata = "dart_package_metadata", _dart_test = "dart_test", _dart_wasm_binary = "dart_wasm_binary")
load("@rules_dart//dart:providers.bzl", "DartAnalyzableInfo", "DartCompileInfo", "DartInfo", "DartRecordedUsesInfo")
load("//core:entry.bzl", "dx_entry_quality_srcs", "dx_infer_main", "dx_main_candidates", "dx_srcs_with")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:platform_key.bzl", "only_on")
load("//core:platform_support.bzl", "compatible_with")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_kwargs", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_upstream", "dx_upstream_tags", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//dart/private:dart_config.bzl", _dart_config = "dart_config")
load("//dart/private:platforms.bzl", DART_SUPPORT = "PLATFORM_SUPPORT")
load("//dart/private/fuzz:harness.bzl", "dart_fuzz_harness")
load("//dart/private/quality:checks.bzl", "DART_CHECKS", "DART_SOURCE_SPECS")
load("//tools/docs/dart:aspect.bzl", "DART_DOCS_ATTRS", "dart_library_docs")

visibility(["//dart", "//dart/private/tools", "//dart/private/tools/lock", "//dart/private/tools/tests", "//dart/tests", "//dart/tests/conformance", "//dart/tests/fixtures/codegen", "//dart/tests/fixtures/dart_app/model", "//dart/tests/fixtures/runtime", "//flutter/private"])

dart_config = _dart_config

DART_SOURCE_EXTS = [".dart"]

DART_COMPATIBLE_WITH = compatible_with(DART_SUPPORT)

_DART = dx_language_spec(what = "dart_*", quality_specs = DART_SOURCE_SPECS, allow_files = DART_SOURCE_EXTS)

_dart_library_forward = dx_library_forward_rule(
    _DART,
    dx_forward_spec(
        provides = [DartInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DartInfo, "DartInfo")],
        upstream_providers = [[DartInfo]],
        extra_attrs = DART_DOCS_ATTRS,
        runtime = "besteffort",
    ),
)

def _dart_launcher_config(ctx):
    """Links the upstream launcher configuration beside the forwarder's link, which the launcher reads before following the link."""
    groups = dx_upstream(ctx)[OutputGroupInfo]

    if not hasattr(groups, "launcher_config"):
        fail("%s: rules_dart names no launcher_config output group; apply @rules_dx//patches:rules_dart/launcher_config_output_group.patch in the rules_dart single_version_override (dx generate --apply writes it)" % ctx.label)
    configs = groups.launcher_config.to_list()
    if not configs:
        return None
    config = ctx.actions.declare_file(ctx.label.name + ".launcher.json")
    ctx.actions.symlink(output = config, target_file = configs[0])
    return ctx.runfiles(files = [config])

_dart_binary_forward = dx_executable_forward_rule(
    _DART,
    "executable",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES + [DartAnalyzableInfo, DartCompileInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo"), (DartCompileInfo, "DartCompileInfo")],
        upstream_providers = [[DartAnalyzableInfo, DartCompileInfo]],
        quiet_providers = [DartRecordedUsesInfo],
        coverage_runfiles = _dart_launcher_config,
    ),
)

_dart_web_forward = dx_library_forward_rule(
    _DART,
    dx_forward_spec(
        provides = [DartAnalyzableInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DartAnalyzableInfo, "DartAnalyzableInfo")],
        upstream_providers = [[DartAnalyzableInfo]],
        runtime = "besteffort",
    ),
)

_dart_forward_test = dx_executable_forward_rule(
    _DART,
    "test",
    dx_forward_spec(
        provides = DX_EXEC_PROVIDES + [DartAnalyzableInfo],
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
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    dx_wrap(name, _dart_library, _dart_library_forward, srcs or [], visibility = visibility, checks = DART_CHECKS, outputs = {"docs": dart_library_docs}, **kwargs)

_DART_WEB_RULES = {"web": _dart_js_binary, "web_wasm32": _dart_wasm_binary}

def _dart_web_rule(name, platforms):
    """Returns the rule that compiles for the listed web platform, or None for a native binary."""
    web = [entry for entry in platforms or [] if entry in _DART_WEB_RULES]
    if not web:
        return None
    if len(platforms) > 1:
        fail("dart_binary //" + native.package_name() + ":" + name + ": write one binary for " + web[0] + " and one for the other platforms")
    return _DART_WEB_RULES[web[0]]

def dart_binary(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over dart_binary. main is name.dart, then bin/name.dart, else the single src. platforms = ["web"] compiles to JavaScript and ["web_wasm32"] to Wasm."""
    main = dx_infer_main("dart_binary", name, main, srcs, dx_main_candidates(name, ".dart", ["bin"]))
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    upstream_rule, forward_rule = _dart_binary, _dart_binary_forward
    forward_extra = {}
    web_rule = _dart_web_rule(name, kwargs.get("platforms"))
    if web_rule:
        kwargs.pop("platforms")
        upstream_rule, forward_rule = web_rule, _dart_web_forward
        forward_extra = {"sets_min_os": True}
    dx_wrap_binary(name, upstream_rule, forward_rule, srcs, visibility = visibility, checks = DART_CHECKS, upstream_kwargs = dict(kwargs, main = main), extra_forward_kwargs = forward_extra, quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

def dart_test(name, *, srcs = None, main = None, visibility = None, **kwargs):
    """Thin wrapper over dart_test. main is name.dart, then test/name.dart, else the single src."""
    main = dx_infer_main("dart_test", name, main, srcs, dx_main_candidates(name, ".dart", ["test"]))
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    dx_wrap_test(name, _dart_test, _dart_forward_test, srcs, visibility = visibility, checks = DART_CHECKS, upstream_kwargs = dict(kwargs, main = main), quality_srcs = dx_entry_quality_srcs(main, srcs), **kwargs)

_dart_benchmark_lib = dx_private_dep_rule(
    Label("//dart/private/bench"),
    [DartInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo, OutputGroupInfo],
    "Provides the dx_bench package dart_bench links.",
)

def dart_bench(name, *, srcs = None, main = None, deps = None, tags = None, **kwargs):
    """A dart_test run by dx bench: `main` calls runBenchmarks from package:dx_bench with BenchmarkBase objects."""
    main = dx_infer_main("dart_bench", name, main, srcs, dx_main_candidates(name, ".dart", ["test"]))
    dx_lib_bench_test(name, _dart_benchmark_lib, dart_test, dict(kwargs, srcs = srcs, main = main, deps = deps), tags = tags)

def _dart_fuzz_binary(name, *, harness_file, deps = None, data = None, visibility = None, **kwargs):
    harness = name + "_harness"
    dart_fuzz_harness(
        name = harness,
        config = name + "_config.json",
        deps = deps or [],
        harness = harness_file,
        main = name + "_main.dart",
        tags = dx_upstream_tags(kwargs.get("tags")),
        testonly = True,
        visibility = ["//visibility:private"],
    )
    kwargs = dx_language_kwargs(kwargs, compatible_with = DART_COMPATIBLE_WITH)
    sources = dx_srcs_with(kwargs.pop("srcs", None), harness_file)
    upstream = dict(
        kwargs,
        main = ":" + name + "_main.dart",
        deps = (deps or []) + [Label("//dart/private/fuzz:driver")],
        data = (data or []) + [":" + harness],
    )
    dx_wrap_binary(name, _dart_binary, _dart_binary_forward, sources, checks = DART_CHECKS, visibility = visibility, upstream_kwargs = upstream, **kwargs)

def _dart_fuzz_alias(name, *, binary, **kwargs):
    kwargs.pop("data", None)
    native.alias(name = name, actual = binary, **kwargs)

def dart_fuzz_test(name, *, srcs = None, main = None, tags = None, visibility = None, **kwargs):
    """Fuzzes the fuzzTarget of the Dart harness in main with libFuzzer under dx fuzz. main is name.dart, else the single src."""
    main = dx_infer_main("dart_fuzz_test", name, main, srcs, dx_main_candidates(name, ".dart"))
    linux = only_on([Label("@platforms//os:linux")])
    dx_fuzz_test(
        name,
        _dart_fuzz_binary,
        {"harness_file": main, "srcs": srcs or [], "target_compatible_with": linux},
        tags = tags,
        visibility = visibility,
        fuzz_rule = _dart_fuzz_alias,
        fuzz_kwargs = {"binary": ":" + name + "_bin"},
        compatible_with = linux,
        **kwargs,
    )
