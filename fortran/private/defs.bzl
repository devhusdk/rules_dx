"""Thin Fortran wrappers over rules_fortran, linked by the C++ toolchain."""

load("@rules_cc//cc:defs.bzl", _cc_binary = "cc_binary", _cc_library = "cc_library", _cc_test = "cc_test")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_cc//cc/common:debug_package_info.bzl", "DebugPackageInfo")
load("@rules_fortran//fortran:defs.bzl", "FortranInfo", _fortran_library = "fortran_library")
load("//cc/private:defs.bzl", "cc_libfuzzer_inputs")
load("//core:cc_driver.bzl", "CL_PATH_MAP_FEATURE")
load("//core:debug_symbols.bzl", "dx_debug_symbols")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:fuzz_bench.bzl", "dx_lib_bench_test")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//fortran/private/quality:checks.bzl", "FORTRAN_CHECKS", "FORTRAN_EXTENSIONS", "FORTRAN_SOURCE_SPECS")
load("//tools/coverage/kcov:kcov.bzl", "KCOV_UPSTREAM_SETTINGS", "dx_kcov_attrs", "dx_kcov_test_coverage", "dx_kcov_tools", "kcov_upstream_settings")
load("//tools/docs/fortran:aspect.bzl", "FORTRAN_DOCS_ATTRS", "fortran_library_docs")
load(":kwargs.bzl", "fortran_library_kwargs", "fortran_link_kwargs", "fortran_package_kwargs", "fortran_with_defaults", _FORTRAN_COMPATIBLE_WITH = "FORTRAN_COMPATIBLE_WITH")

visibility("public")

FORTRAN_COMPATIBLE_WITH = _FORTRAN_COMPATIBLE_WITH

_SOURCE_EXTS = ["." + ext for ext in FORTRAN_EXTENSIONS]

_FORTRAN_LANGUAGE = dx_language_spec(what = "fortran_*", quality_specs = FORTRAN_SOURCE_SPECS, allow_files = _SOURCE_EXTS)

_HDRS = {"hdrs": attr.label_list(
    doc = "Files the sources include.",
    allow_files = True,
)}

def _hdrs(kwargs):
    return {"hdrs": kwargs.get("hdrs")}

_LIBRARY_PROVIDES = [FortranInfo, CcInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo]

_library_forward = dx_library_forward_rule(
    _FORTRAN_LANGUAGE,
    dx_forward_spec(
        provides = _LIBRARY_PROVIDES,
        required_providers = [(FortranInfo, "FortranInfo"), (CcInfo, "CcInfo")],
        upstream_providers = [[FortranInfo]],
        extra_attrs = FORTRAN_DOCS_ATTRS | _HDRS,
        extra_quality_attrs = _HDRS.keys(),
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

_binary_forward = dx_executable_forward_rule(
    _FORTRAN_LANGUAGE,
    "executable",
    dx_forward_spec(extra_attrs = _HDRS, extra_quality_attrs = _HDRS.keys(), quiet_providers = [CcInfo, DebugPackageInfo]),
)

def _kcov_upstream_impl(settings, _attr):
    """Builds the test upstream for kcov under coverage: debug info, unstripped, uninstrumented."""
    return kcov_upstream_settings(settings, "//fortran:kcov")

_kcov_upstream = transition(
    implementation = _kcov_upstream_impl,
    inputs = KCOV_UPSTREAM_SETTINGS,
    outputs = ["//fortran:kcov"] + KCOV_UPSTREAM_SETTINGS,
)

def _fortran_test_coverage(ctx, upstream):
    """Runs the upstream Fortran test under kcov on Linux."""
    deps = [dep[InstrumentedFilesInfo].instrumented_files for dep in ctx.attr.deps if InstrumentedFilesInfo in dep]
    sources = [f for f in depset(ctx.files.srcs, transitive = deps).to_list() if "." + f.extension in _SOURCE_EXTS]
    return dx_kcov_test_coverage(ctx, upstream, sources, ["upstream", "deps"])

_fortran_forward_test = dx_executable_forward_rule(
    _FORTRAN_LANGUAGE,
    "test",
    dx_forward_spec(
        extra_attrs = dx_lcov_merger_attr() | dx_kcov_attrs() | {
            "deps": attr.label_list(doc = "Dependencies of the wrapped test, whose sources count for coverage."),
        } | _HDRS,
        extra_quality_attrs = _HDRS.keys(),
        quiet_providers = [CcInfo, DebugPackageInfo],
        upstream_cfg = _kcov_upstream,
        coverage_providers = _fortran_test_coverage,
        coverage_tools = dx_kcov_tools(),
    ),
)

def library_name(name):
    """Returns the name of the private Fortran library behind one executable."""
    return name + "_fortran"

def _linked(cc_rule):
    def _macro(name, visibility = None, **kwargs):
        lib = fortran_library_kwargs(kwargs)
        _fortran_library(name = library_name(name), visibility = ["//visibility:private"], **lib)
        cc_rule(name = name, visibility = visibility, deps = [":" + library_name(name)], **fortran_link_kwargs(kwargs))

    return _macro

_fortran_cc_binary = _linked(_cc_binary)

_fortran_cc_test = _linked(_cc_test)

def fortran_library(name, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over the rules_fortran fortran_library rule."""
    dx_wrap(name, _fortran_library, _library_forward, srcs or [], visibility = visibility, checks = FORTRAN_CHECKS, extra_forward_kwargs = _hdrs(kwargs), outputs = {"docs": fortran_library_docs}, **fortran_with_defaults(kwargs))

def fortran_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Compiles Fortran sources with rules_fortran and links them with cc_binary."""
    dx_wrap_binary(name, _fortran_cc_binary, _binary_forward, srcs or [], visibility = visibility, checks = FORTRAN_CHECKS, extra_forward_kwargs = _hdrs(kwargs), **fortran_with_defaults(kwargs))
    dx_debug_symbols(name, kwargs, visibility = visibility)

def fortran_test(name, *, srcs = None, visibility = None, **kwargs):
    """Compiles Fortran sources with rules_fortran and links them with cc_test."""
    dx_wrap_test(name, _fortran_cc_test, _fortran_forward_test, srcs or [], visibility = visibility, checks = FORTRAN_CHECKS, extra_forward_kwargs = {"deps": kwargs.get("deps", [])} | _hdrs(kwargs), **fortran_with_defaults(kwargs))

_fortran_bench_lib = dx_private_dep_rule(Label("//fortran/private/bench:dx_bench"), _LIBRARY_PROVIDES, "Provides the dx_bench module fortran_bench requires.")

def fortran_bench(name, *, srcs = None, deps = None, tags = None, **kwargs):
    """A fortran_test run by dx bench: the program calls dx_benchmark(name, subroutine) from the dx_bench module, which times it with system_clock and writes dx-bench.json."""
    dx_lib_bench_test(name, _fortran_bench_lib, fortran_test, dict(kwargs, srcs = srcs, deps = deps), tags = tags)

_SANCOV_LINKOPTS = [
    token
    for option in [
        "--lto-newpm-passes=lto<O1>,sancov-module",
        "-mllvm",
        "-sanitizer-coverage-level=3",
        "-mllvm",
        "-sanitizer-coverage-inline-8bit-counters",
        "-mllvm",
        "-sanitizer-coverage-pc-table",
        "-mllvm",
        "-sanitizer-coverage-trace-compares",
    ]
    for token in ["-Xlinker", option]
]

def fortran_fuzz_test(name, *, srcs = None, deps = None, visibility = None, tags = None, linkopts = None, **kwargs):
    """Compiles a Fortran harness that defines LLVMFuzzerTestOneInput into a libFuzzer binary with coverage of its Fortran code."""
    fuzzer = cc_libfuzzer_inputs(name, tags)
    sancov = select({
        Label("//core:windows_libfuzzer"): [],
        Label("@llvm//config:fuzzer_enabled"): _SANCOV_LINKOPTS,
        "//conditions:default": [],
    })
    dx_fuzz_test(name, fortran_binary, {"srcs": srcs, "deps": (deps or []) + fuzzer.driver, "linkopts": fuzzer.linkopts + sancov + (linkopts or [])}, tags = tags, visibility = visibility, windows_libfuzzer = True, **kwargs)

def fpm_package(name, source_dir, defines = [], deps = [], include_dirs = ["include"], libs = [], preprocess = False):
    """Builds a locked fpm package from every Fortran and C source under its library source directory."""
    srcs = native.glob([source_dir + "/**/*" + ext for ext in _SOURCE_EXTS], allow_empty = True)
    c_srcs = native.glob([source_dir + "/**/*.c"], allow_empty = True)
    directories = [source_dir] + include_dirs
    c_deps = []
    if c_srcs:
        c_deps = [":" + name + "_c"]
        _cc_library(
            name = name + "_c",
            srcs = c_srcs,
            hdrs = native.glob([directory + "/**/*.h" for directory in directories], allow_empty = True),
            features = [CL_PATH_MAP_FEATURE],
            includes = directories,
            deps = libs,
            linkopts = select({
                Label("@platforms//os:windows"): [],
                "//conditions:default": ["-ldl"],
            }),
            target_compatible_with = FORTRAN_COMPATIBLE_WITH,
        )
    preprocessed = preprocess or [src for src in srcs if src.rpartition(".")[2].startswith("F")]
    dx_wrap(
        name,
        _fortran_library,
        _library_forward,
        srcs,
        visibility = ["//visibility:public"],
        checks = FORTRAN_CHECKS,
        **fortran_package_kwargs({
            "copts": ["-cpp"] if preprocess else [],
            "defines": defines if preprocessed else [],
            "deps": deps + libs + c_deps,
            "hdrs": native.glob([directory + "/**" for directory in directories], allow_empty = True, exclude = srcs + c_srcs),
            "includes": directories,
        }),
    )
