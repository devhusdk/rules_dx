"""Thin D wrappers over rules_d."""

load("@rules_d//d:defs.bzl", _d_binary = "d_binary", _d_library = "d_library", _d_test = "d_test")
load("@rules_d//d/private:providers.bzl", "DInfo")
load("//core:coverage_tools.bzl", "coverage_tool")
load("//core:entry.bzl", "dx_require_srcs")
load("//core:fuzz.bzl", "DX_LLVM_ASAN_DYLIB", "dx_fuzz_test", "dx_libfuzzer_flags", "dx_libfuzzer_inputs")
load("//core:fuzz_bench.bzl", "dx_bench_test")
load("//core:native_test.bzl", "native_test")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "DX_EXEC_PROVIDES", "dx_append_flags", "dx_executable_forward_rule", "dx_forward_spec", "dx_forwarded_run_environment", "dx_language_spec", "dx_lcov_merger_attr", "dx_library_forward_rule", "dx_private_dep_rule", "dx_upstream_tags", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//d/private/quality:checks.bzl", "D_CHECKS", "D_SOURCE_SPECS")
load("//tools/docs/d:aspect.bzl", "D_DOCS_ATTRS", "d_library_docs")
load(":kwargs.bzl", "d_kwargs", _D_COMPATIBLE_WITH = "D_COMPATIBLE_WITH")

visibility(["//d", "//d/private/fuzz", "//d/tests", "//d/tests/conformance", "//d/tests/fixtures/bench", "//d/tests/fixtures/cc_interop", "//d/tests/fixtures/coverage", "//d/tests/fixtures/d_app/diagnostics", "//d/tests/fixtures/fuzz", "//d/tests/fixtures/hello", "//d/tests/fixtures/library_link", "//tools/docs/d/fixture"])

D_COMPATIBLE_WITH = _D_COMPATIBLE_WITH

_D_EXEC_PROVIDES = DX_EXEC_PROVIDES

_EXTS = [".d", ".di"]

_D = dx_language_spec(what = "d_*", quality_specs = D_SOURCE_SPECS, allow_files = _EXTS)

_d_library_forward = dx_library_forward_rule(
    _D,
    dx_forward_spec(
        provides = [DInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DInfo, "DInfo")],
        upstream_providers = [[DInfo]],
        extra_attrs = D_DOCS_ATTRS,
        runtime = "besteffort",
        instrument_srcs = True,
    ),
)

_d_binary_forward = dx_executable_forward_rule(
    _D,
    "executable",
    dx_forward_spec(
        provides = _D_EXEC_PROVIDES,
    ),
)

def _d_test_coverage(ctx, upstream):
    """Runs the upstream test under the launcher that turns ldc's .lst files into LCOV."""
    instrumented = coverage_common.instrumented_files_info(
        ctx,
        source_attributes = ["srcs"],
        dependency_attributes = ["upstream", "deps"],
    )
    sources = depset(ctx.files.srcs, transitive = [dep[DInfo].interface_srcs for dep in ctx.attr.deps if DInfo in dep])
    exe = upstream[DefaultInfo].files_to_run.executable
    launcher = ctx.attr.d_coverage_launcher[0][DefaultInfo]
    env = {}
    env["DX_D_COVERAGE_UPSTREAM"] = rlocation_path(ctx, exe)
    env["DX_RUNTIME_TOOL"] = "d_coverage"
    return struct(
        instrumented = instrumented,
        env = dx_forwarded_run_environment(upstream, env),
        runfiles = ctx.runfiles(files = [exe], transitive_files = sources).merge(launcher.default_runfiles),
        executable = ctx.executable.d_coverage_launcher,
    )

_d_forward_test = dx_executable_forward_rule(
    _D,
    "test",
    dx_forward_spec(
        provides = _D_EXEC_PROVIDES,
        extra_attrs = dx_lcov_merger_attr() | {
            "deps": attr.label_list(doc = "Dependencies of the wrapped test, whose sources count for coverage."),
        },
        coverage_providers = _d_test_coverage,
        coverage_tools = {"d_coverage_launcher": coverage_tool(Label("@dx_prebuilt//:runtime"), cfg = no_coverage_transition)},
    ),
)

def d_quality_srcs(srcs, string_srcs = None):
    """Returns the hand-written D sources a target owns: srcs without any string import file."""
    excluded = string_srcs or []
    if "select" in [type(srcs), type(excluded)]:
        return srcs
    return [s for s in (srcs or []) if s not in excluded]

def _cover(kwargs):
    """Adds ldc's -cov to dopts under bazel coverage."""
    return dx_append_flags(kwargs, "dopts", select({
        Label("//d:coverage"): ["-cov"],
        "//conditions:default": [],
    }))

def _fuzz_coverage(kwargs):
    """Adds the coverage counters libFuzzer reads to dopts below a d_fuzz_test."""
    return dx_append_flags(kwargs, "dopts", dx_libfuzzer_flags())

def d_library(name, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over the rules_d d_library rule."""
    kwargs = d_kwargs("d_library", name, kwargs)
    kwargs = _fuzz_coverage(_cover(kwargs))
    quality_srcs = d_quality_srcs(srcs, kwargs.get("string_srcs"))
    dx_wrap(name, _d_library, _d_library_forward, srcs, visibility = visibility, checks = D_CHECKS, outputs = {"docs": d_library_docs}, quality_srcs = quality_srcs, **kwargs)

def _declare_binary(name, srcs, visibility, kwargs, extra_srcs = []):
    kwargs = d_kwargs("d_binary", name, kwargs)
    quality_srcs = d_quality_srcs(srcs, kwargs.get("string_srcs"))
    upstream = dict(kwargs, tags = dx_upstream_tags(kwargs.get("tags", None)))
    dx_wrap_binary(name, _d_binary, _d_binary_forward, (srcs or []) + extra_srcs if extra_srcs else srcs, visibility = visibility, checks = D_CHECKS, upstream_kwargs = upstream, quality_srcs = quality_srcs, **kwargs)

def d_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over the rules_d d_binary rule."""
    _declare_binary(name, srcs, visibility, kwargs)

_COUNT_TESTS = Label("//d/private:count_tests.d")

def d_test(name, *, srcs = None, visibility = None, **kwargs):
    """Thin wrapper over the rules_d d_test rule. A test without unittest blocks fails, unless its sources have their own main."""
    dx_require_srcs("d_test", name, srcs)
    kwargs = d_kwargs("d_test", name, kwargs)
    quality_srcs = d_quality_srcs(srcs, kwargs.get("string_srcs"))
    kwargs = _cover(kwargs)
    dx_wrap_test(name, _d_test, _d_forward_test, srcs + [_COUNT_TESTS], visibility = visibility, checks = D_CHECKS, quality_srcs = quality_srcs, extra_forward_kwargs = {"deps": kwargs.get("deps", [])}, **kwargs)

_d_fuzzer_driver = dx_private_dep_rule(
    Label("//d/private/fuzz:fuzz_driver"),
    [DInfo, DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
    "Provides the driver d_fuzz_test links when libFuzzer is not linked.",
)

_FUZZ_OPTIONS = Label("//d/private:fuzz_options.d")

def _d_fuzz_binary(name, *, srcs = None, visibility = None, **kwargs):
    """A d_binary without leak detection, which reports memory that only the D garbage collector refers to."""
    _declare_binary(name, srcs, visibility, kwargs, extra_srcs = [_FUZZ_OPTIONS])

def d_fuzz_test(name, *, srcs = None, visibility = None, tags = None, dopts = None, linkopts = None, **kwargs):
    """A libFuzzer binary with AddressSanitizer, which Windows leaves out, plus a `<name>_run` runner for `dx fuzz`."""
    fuzzer = dx_libfuzzer_inputs(name, _d_fuzzer_driver, dx_upstream_tags(tags), msvc = True, target_compatible_with = D_COMPATIBLE_WITH)
    deps = (kwargs.pop("deps", None) or []) + fuzzer.driver
    dx_fuzz_test(name, _d_fuzz_binary, {"srcs": srcs, "deps": deps, "dopts": fuzzer.copts + (dopts or []), "linkopts": fuzzer.linkopts + (linkopts or [])}, tags = tags, visibility = visibility, compatible_with = D_COMPATIBLE_WITH, windows_libfuzzer = True, fuzz_kwargs = {"runtime_dlls": DX_LLVM_ASAN_DYLIB}, **kwargs)

def d_bench(name, *, srcs = None, visibility = None, tags = None, **kwargs):
    """A d_binary run by `dx bench`; it writes dx-bench.json to TEST_UNDECLARED_OUTPUTS_DIR."""
    dx_bench_test(
        name,
        d_binary,
        native_test,
        kwargs,
        tags = tags,
        visibility = visibility,
        binary_kwargs = {"srcs": srcs},
        compatible_with = D_COMPATIBLE_WITH,
        runner_kwargs = {"src": ":" + name + "_bin"},
    )
