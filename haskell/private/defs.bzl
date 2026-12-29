"""Thin Haskell wrappers over rules_haskell."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:cc_shared_library_info.bzl", "CcSharedLibraryInfo")
load("@rules_haskell//haskell:defs.bzl", _haskell_binary = "haskell_binary", _haskell_library = "haskell_library", _haskell_test = "haskell_test")
load("@rules_haskell//haskell:providers.bzl", "HaskellInfo", _HaskellCoverageInfo = "HaskellCoverageInfo", _HaskellLibraryInfo = "HaskellLibraryInfo")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:native_test.bzl", "native_test")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//haskell/private/coverage:coverage.bzl", "dx_haskell_coverage_attrs", "dx_haskell_coverage_tools", "dx_haskell_test_coverage")
load("//haskell/private/quality:checks.bzl", "HASKELL_CHECKS", "HASKELL_SOURCE_SPECS")
load("//haskell/private/toolchain:transition.bzl", "GHC_MINGW_ATTRS", "ghc_mingw_on_windows", "ghc_mingw_transition")
load("//tools/docs/haskell:aspect.bzl", "HASKELL_DOCS_ATTRS", "haskell_library_docs")
load(":cabal_paths.bzl", "cabal_paths_module")
load(":kwargs.bzl", "haskell_kwargs", "haskell_upstream_kwargs", _HASKELL_COMPATIBLE_WITH = "HASKELL_COMPATIBLE_WITH")

visibility(["//haskell", "//haskell/private/coverage", "//haskell/private/tools/weeder", "//haskell/tests", "//haskell/tests/conformance", "//haskell/tests/conformance/lock", "//haskell/tests/fixtures/bench", "//haskell/tests/fixtures/coverage", "//haskell/tests/fixtures/hackage_exe", "//haskell/tests/fixtures/runtime", "//tools/docs/haskell/fixture"])

HASKELL_COMPATIBLE_WITH = _HASKELL_COMPATIBLE_WITH

GMP = Label("@dx_haskell_toolchains//lib:gmp")

_SOURCES = [".hs", ".lhs", ".hsc", ".hs-boot", ".lhs-boot"]

_HASKELL_LANGUAGE = dx_language_spec(what = "haskell_*", quality_specs = HASKELL_SOURCE_SPECS, allow_files = _SOURCES)

_FORWARD_ATTRS = GHC_MINGW_ATTRS | {"extra_srcs": attr.label_list(
    doc = "Files the compile reads, such as one that Template Haskell embeds.",
    allow_files = True,
)}

def _forward_kwargs(kwargs):
    return {"extra_srcs": kwargs.get("extra_srcs"), "ghc_mingw": ghc_mingw_on_windows()}

_haskell_library_forward = dx_library_forward_rule(
    _HASKELL_LANGUAGE,
    dx_forward_spec(
        provides = [HaskellInfo, _HaskellLibraryInfo, CcInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(HaskellInfo, "HaskellInfo"), (_HaskellLibraryInfo, "HaskellLibraryInfo"), (CcInfo, "CcInfo")],
        upstream_providers = [[HaskellInfo, _HaskellLibraryInfo]],
        quiet_providers = [CcSharedLibraryInfo, _HaskellCoverageInfo],
        extra_attrs = _FORWARD_ATTRS | HASKELL_DOCS_ATTRS,
        extra_quality_attrs = ["extra_srcs"],
        runtime = "besteffort",
        upstream_cfg = ghc_mingw_transition,
    ),
)

_haskell_forward_binary = dx_executable_forward_rule(
    _HASKELL_LANGUAGE,
    "executable",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        extra_attrs = _FORWARD_ATTRS,
        extra_quality_attrs = ["extra_srcs"],
        quiet_providers = [CcInfo, HaskellInfo],
        upstream_cfg = ghc_mingw_transition,
    ),
)

_haskell_forward_test = dx_executable_forward_rule(
    _HASKELL_LANGUAGE,
    "test",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        extra_attrs = dx_lcov_merger_attr() | dx_haskell_coverage_attrs() | _FORWARD_ATTRS,
        extra_quality_attrs = ["extra_srcs"],
        quiet_providers = [CcInfo, HaskellInfo],
        coverage_providers = dx_haskell_test_coverage,
        coverage_tools = dx_haskell_coverage_tools(),
        upstream_cfg = ghc_mingw_transition,
    ),
)

def with_gmp(deps):
    """Returns executable deps with the GMP runtime that ghc-bignum links added once."""
    if type(deps) == "select":
        return deps + [GMP]
    deps = list(deps or [])
    if GMP not in deps and str(GMP) not in deps:
        deps.append(GMP)
    return deps

def haskell_library(name, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over the rules_haskell haskell_library macro."""
    kwargs = haskell_kwargs(kwargs)
    dx_wrap(name, _haskell_library, _haskell_library_forward, srcs or [], visibility = visibility, checks = HASKELL_CHECKS, outputs = {"docs": haskell_library_docs}, upstream_kwargs = haskell_upstream_kwargs(kwargs, library = True), extra_forward_kwargs = _forward_kwargs(kwargs), **kwargs)

def haskell_cabal_paths(name, *, src, visibility = None, **kwargs):
    """A haskell_library with the `Paths_<package>` module that Cabal makes.

    The module exports `version`, read from the .cabal file. It has no
    functions for the data files of the package.

    Args:
        name: the name of the library.
        src: the .cabal file, named after the package.
        visibility: the visibility of the library.
        **kwargs: other attributes of haskell_library.
    """
    cabal_paths_module(name = name + "_module", src = src, tags = ["manual"], visibility = ["//visibility:private"])
    haskell_library(
        name = name,
        srcs = [":" + name + "_module"],
        visibility = visibility,
        deps = [Label("@dx_haskell_toolchains//lib:base")],
        **kwargs,
    )

def _wrap_executable(wrap, upstream_rule, forward_rule, name, srcs, visibility, kwargs):
    kwargs = haskell_kwargs(kwargs)
    upstream = haskell_upstream_kwargs(kwargs)
    upstream["deps"] = with_gmp(upstream.get("deps"))
    wrap(name, upstream_rule, forward_rule, srcs or [], visibility = visibility, checks = HASKELL_CHECKS, upstream_kwargs = upstream, extra_forward_kwargs = _forward_kwargs(kwargs), **kwargs)

def haskell_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Wraps the rules_haskell haskell_binary macro with strict ghcopts and GMP in deps."""
    _wrap_executable(dx_wrap_binary, _haskell_binary, _haskell_forward_binary, name, srcs, visibility, kwargs)

def haskell_test(name, *, srcs = None, visibility = None, **kwargs):
    """Wraps the rules_haskell haskell_test macro with strict ghcopts and GMP in deps."""
    _wrap_executable(dx_wrap_test, _haskell_test, _haskell_forward_test, name, srcs, visibility, kwargs)

def haskell_bench(name, *, srcs = None, visibility = None, tags = None, **kwargs):
    """A haskell_binary of tasty-bench benchmarks plus a `<name>` runner that writes dx-bench.json for `dx bench`."""
    dx_bench_test(
        name,
        haskell_binary,
        native_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs or []},
        runner_kwargs = {"src": Label("//haskell/private/bench:bench_run")},
        pass_binary = True,
    )
