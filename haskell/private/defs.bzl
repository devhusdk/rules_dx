"""Thin Haskell wrappers over rules_haskell."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_haskell//haskell:defs.bzl", _haskell_binary = "haskell_binary", _haskell_library = "haskell_library", _haskell_test = "haskell_test")
load("@rules_haskell//haskell:providers.bzl", _HaskellCoverageInfo = "HaskellCoverageInfo", _HaskellInfo = "HaskellInfo", _HaskellLibraryInfo = "HaskellLibraryInfo")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_upstream_tags", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//haskell/private/coverage:coverage.bzl", "dx_haskell_coverage_attrs", "dx_haskell_test_coverage")
load("//haskell/private/toolchain:transition.bzl", "GHC_MINGW_ATTRS", "ghc_mingw_on_windows", "ghc_mingw_transition")
load("//tools/coverage:sh_test.bzl", "sh_test")
load(":kwargs.bzl", "haskell_kwargs", "haskell_upstream_kwargs", _DEFAULT_GHCOPTS = "DEFAULT_GHCOPTS", _DEFAULT_LIBRARY_GHCOPTS = "DEFAULT_LIBRARY_GHCOPTS", _HASKELL_CELLS = "HASKELL_CELLS", _HASKELL_COMPATIBLE_WITH = "HASKELL_COMPATIBLE_WITH")

DEFAULT_GHCOPTS = _DEFAULT_GHCOPTS
DEFAULT_LIBRARY_GHCOPTS = _DEFAULT_LIBRARY_GHCOPTS
HASKELL_CELLS = _HASKELL_CELLS
HASKELL_COMPATIBLE_WITH = _HASKELL_COMPATIBLE_WITH

HaskellInfo = _HaskellInfo

HaskellLibraryInfo = _HaskellLibraryInfo

GMP = Label("@dx_haskell_toolchains//lib:gmp")

_HASKELL = [("haskell", ["hs"])]

_SOURCES = [".hs", ".lhs", ".hsc", ".hs-boot", ".lhs-boot"]

_HASKELL_LANGUAGE = dx_language_spec(what = "haskell_*", quality_specs = _HASKELL, allow_files = _SOURCES)

_haskell_library_forward = dx_library_forward_rule(
    _HASKELL_LANGUAGE,
    dx_forward_spec(
        provides = [_HaskellInfo, _HaskellLibraryInfo, CcInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(_HaskellInfo, "HaskellInfo"), (_HaskellLibraryInfo, "HaskellLibraryInfo"), (CcInfo, "CcInfo")],
        upstream_providers = [[_HaskellInfo, _HaskellLibraryInfo]],
        quiet_providers = [_HaskellCoverageInfo],
        extra_attrs = GHC_MINGW_ATTRS,
        runtime = "besteffort",
        upstream_cfg = ghc_mingw_transition,
    ),
)

_haskell_forward_binary = dx_executable_forward_rule(
    _HASKELL_LANGUAGE,
    "executable",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        extra_attrs = GHC_MINGW_ATTRS,
        quiet_providers = [_HaskellInfo],
        upstream_cfg = ghc_mingw_transition,
    ),
)

_haskell_forward_test = dx_executable_forward_rule(
    _HASKELL_LANGUAGE,
    "test",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        extra_attrs = dx_lcov_merger_attr() | dx_haskell_coverage_attrs() | GHC_MINGW_ATTRS,
        quiet_providers = [_HaskellInfo],
        coverage_providers = dx_haskell_test_coverage,
        upstream_cfg = ghc_mingw_transition,
    ),
)

def with_gmp(deps, gmp = GMP):
    """Returns executable deps with the GMP runtime that ghc-bignum links added once."""
    if type(deps) == "select":
        return deps + [gmp]
    deps = list(deps or [])
    if gmp not in deps and str(gmp) not in deps:
        deps.append(gmp)
    return deps

def _forward_kwargs(kwargs, testonly):
    out = {"ghc_mingw": ghc_mingw_on_windows()}
    if testonly:
        out["testonly"] = True
    for key in ("tags", "target_compatible_with"):
        if kwargs.get(key) != None:
            out[key] = kwargs[key]
    return out

def haskell_library(name, srcs = None, visibility = None, testonly = False, **kwargs):
    """Thin wrapper over the rules_haskell haskell_library macro."""
    srcs = srcs or []
    kwargs = haskell_kwargs(kwargs)
    upstream = haskell_upstream_kwargs(kwargs, library = True)
    upstream["tags"] = dx_upstream_tags(upstream.get("tags"))
    _haskell_library(name = name + "_upstream", srcs = srcs, testonly = testonly, visibility = ["//visibility:private"], **upstream)
    _haskell_library_forward(name = name, upstream = ":" + name + "_upstream", srcs = srcs, visibility = visibility, **_forward_kwargs(kwargs, testonly))

def haskell_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Wraps the rules_haskell haskell_binary macro with strict ghcopts and GMP in deps."""
    srcs = srcs or []
    kwargs = haskell_kwargs(kwargs)
    upstream = haskell_upstream_kwargs(kwargs)
    upstream["deps"] = with_gmp(upstream.get("deps"))
    dx_wrap_binary(name, _haskell_binary, _haskell_forward_binary, srcs, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = {"ghc_mingw": ghc_mingw_on_windows()}, **kwargs)

def haskell_test(name, *, srcs = None, visibility = None, **kwargs):
    """Wraps the rules_haskell haskell_test macro with strict ghcopts and GMP in deps."""
    srcs = srcs or []
    kwargs = haskell_kwargs(kwargs)
    upstream = haskell_upstream_kwargs(kwargs)
    upstream["deps"] = with_gmp(upstream.get("deps"))
    dx_wrap_test(name, _haskell_test, _haskell_forward_test, srcs, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = {"ghc_mingw": ghc_mingw_on_windows()}, **kwargs)

def haskell_bench(name, *, srcs = None, visibility = None, tags = None, **kwargs):
    """A haskell_binary of tasty-bench benchmarks plus a `<name>` runner that writes dx-bench.json for `dx bench`."""
    dx_bench_test(
        name,
        haskell_binary,
        sh_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs or []},
        runner_kwargs = {"srcs": [Label("//haskell/private:bench_run.sh")]},
        pass_binary = True,
    )
