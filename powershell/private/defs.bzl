"""Minimal PowerShell wrappers."""

load("@rules_powershell//powershell:defs.bzl", _PwshInfo = "PwshInfo", _pwsh_binary = "pwsh_binary", _pwsh_library = "pwsh_library", _pwsh_test = "pwsh_test")
load("//core:entry.bzl", "dx_require_srcs")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_run_environment", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_upstream_tags", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//powershell/private/quality:checks.bzl", "POWERSHELL_CHECKS", "POWERSHELL_SOURCE_SPECS")
load("//tools/docs/powershell:aspect.bzl", "POWERSHELL_DOCS_ATTRS", "powershell_library_docs")
load(":library.bzl", _powershell_source_library = "powershell_source_library")
load(":test_main.bzl", "pwsh_test_main")

visibility(["//powershell", "//powershell/private/bench", "//powershell/private/coverage", "//powershell/private/ide", "//powershell/private/runfiles"])

_DX_POWERSHELL_LIBRARY_PROVIDES = [
    _PwshInfo,
    DefaultInfo,
    InstrumentedFilesInfo,
    QualitySourcesInfo,
]

_DX_POWERSHELL_EXTS = [".ps1", ".psm1", ".psd1"]

_POWERSHELL = dx_language_spec(what = "pwsh_*", quality_specs = POWERSHELL_SOURCE_SPECS, allow_files = _DX_POWERSHELL_EXTS)

_pwsh_library_forward = dx_library_forward_rule(
    _POWERSHELL,
    dx_forward_spec(
        provides = _DX_POWERSHELL_LIBRARY_PROVIDES,
        required_providers = [(_PwshInfo, "PwshInfo")],
        upstream_providers = [[_PwshInfo]],
        extra_attrs = POWERSHELL_DOCS_ATTRS,
        runtime = "besteffort",
    ),
)

_pwsh_forward_binary = dx_executable_forward_rule(
    _POWERSHELL,
    "executable",
    dx_forward_spec(
        upstream_providers = [[_PwshInfo]],
        quiet_providers = [_PwshInfo],
    ),
)

def _workspace_path(file):
    if file.short_path.startswith("../"):
        return file.short_path[3:]
    return file.short_path

def _pwsh_test_coverage(ctx, upstream):
    """Lists the instrumented sources for DxCoverage, which writes the LCOV from Pester."""
    if InstrumentedFilesInfo in upstream:
        instrumented = upstream[InstrumentedFilesInfo]
    else:
        instrumented = coverage_common.instrumented_files_info(
            ctx,
            source_attributes = ["srcs"],
            dependency_attributes = ["upstream"],
        )
    sources = ctx.actions.declare_file(ctx.label.name + ".coverage_sources")
    lines = []
    for file in instrumented.instrumented_files.to_list():
        if file.extension in ["ps1", "psm1"] and not file.short_path.endswith("/DxCoverage/DxCoverage.psm1"):
            lines.append(rlocation_path(ctx, file) + "\t" + _workspace_path(file))
    ctx.actions.write(sources, "\n".join(lines) + "\n")
    env = {}
    env["DX_POWERSHELL_COVERAGE_SOURCES"] = rlocation_path(ctx, sources)
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = ctx.runfiles(files = [sources]),
    )

_pwsh_forward_test = dx_executable_forward_rule(
    _POWERSHELL,
    "test",
    dx_forward_spec(
        upstream_providers = [[_PwshInfo]],
        extra_attrs = dx_lcov_merger_attr(),
        quiet_providers = [_PwshInfo],
        coverage_providers = _pwsh_test_coverage,
        runtime = "mandatory",
    ),
)

def powershell_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over pwsh_library; srcs are .ps1, .psm1 or .psd1 files."""
    dx_wrap(name, _pwsh_library, _pwsh_library_forward, srcs, checks = POWERSHELL_CHECKS, outputs = {"docs": powershell_library_docs}, visibility = visibility, **kwargs)

def powershell_source_library(name, **kwargs):
    """Owns the PowerShell files of one package that belong to no module, such as scripts and settings, for dx format and dx lint."""
    dx_declare_checked(_powershell_source_library, name = name, checks = POWERSHELL_CHECKS, **kwargs)

def powershell_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Binary of optional .ps1 srcs; no other defaults."""
    dx_wrap_binary(name, _pwsh_binary, _pwsh_forward_binary, srcs, checks = POWERSHELL_CHECKS, visibility = visibility, **kwargs)

def powershell_test(name, *, srcs = None, deps = None, visibility = None, **kwargs):
    """Test of one required .ps1 file in srcs, size small. A file with Pester blocks at its top level runs through Invoke-DxPester, any other script runs as it is. The pinned Pester comes after deps."""
    dx_require_srcs("powershell_test", name, srcs)
    main = name + "_main"
    pwsh_test_main(
        name = main,
        testonly = True,
        srcs = srcs,
        tags = dx_upstream_tags(kwargs.get("tags")),
        visibility = ["//visibility:private"],
    )
    deps = (deps or []) + [main]
    dx_wrap_test(name, _pwsh_test, _pwsh_forward_test, [main], quality_srcs = srcs, checks = POWERSHELL_CHECKS, visibility = visibility, deps = deps, **kwargs)

_pwsh_bench_lib = dx_private_dep_rule(Label("//powershell/private/bench:dx_bench"), _DX_POWERSHELL_LIBRARY_PROVIDES, "Provides the DxBench module powershell_bench requires.")

def powershell_bench(name, *, srcs = None, deps = None, tags = None, **kwargs):
    """A powershell_test run by dx bench: the one file in srcs calls Invoke-DxBench with a dictionary of name and script block, which times each with a Stopwatch and writes dx-bench.json."""
    dx_require_srcs("powershell_bench", name, srcs)
    dx_lib_bench_test(name, _pwsh_bench_lib, powershell_test, dict(kwargs, srcs = srcs, deps = deps), tags = tags)
