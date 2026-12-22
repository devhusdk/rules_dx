"""Minimal C# wrappers."""

load("@rules_dotnet//dotnet:defs.bzl", _csharp_binary = "csharp_binary", _csharp_library = "csharp_library", _csharp_test = "csharp_test")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_language_spec", "dx_library_forward_rule", "dx_setdefaults", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//dotnet/private:benchmarkdotnet.bzl", "BENCHMARKDOTNET")
load("//dotnet/private:sharpfuzz.bzl", "sharpfuzz_fuzz")
load("//dotnet/private:wrapper.bzl", "dotnet_binary_forward_spec", "dotnet_library_forward_spec", "dotnet_test_forward_spec", "dotnet_with_defaults")
load(":kwargs.bzl", "csharp_tfm_forward_kwargs")

visibility(["//csharp"])

def _dx_tfm_split_impl(_settings, attr):
    return {tfm: {"@rules_dotnet//dotnet:target_framework": tfm} for tfm in attr.dx_target_frameworks}

_dx_tfm_split = transition(
    implementation = _dx_tfm_split_impl,
    inputs = [],
    outputs = ["@rules_dotnet//dotnet:target_framework"],
)

_DX_CSHARP_TFM_ATTRS = {
    "dx_target_frameworks": attr.string_list(
        doc = "Every target framework the upstream declares; Roslyn analyzes each one.",
    ),
    "dx_tfm_variants": attr.label(
        cfg = _dx_tfm_split,
        doc = "The upstream once per declared target framework; only the Roslyn aspect reads it.",
    ),
}

_CSHARP = dx_language_spec(what = "csharp_*", quality_specs = [("csharp", "cs")], allow_files = [".cs"])

_csharp_library_forward = dx_library_forward_rule(_CSHARP, dotnet_library_forward_spec(_DX_CSHARP_TFM_ATTRS))

_csharp_binary_forward = dx_executable_forward_rule(_CSHARP, "executable", dotnet_binary_forward_spec(_DX_CSHARP_TFM_ATTRS))

_csharp_forward_test = dx_executable_forward_rule(_CSHARP, "test", dotnet_test_forward_spec(_DX_CSHARP_TFM_ATTRS))

def _with_defaults(kwargs):
    """Returns kwargs with the shared .NET defaults and nullable reference types on."""
    return dx_setdefaults(dotnet_with_defaults(kwargs), {"nullable": "enable"})

def csharp_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over csharp_library; target_frameworks defaults to net10.0, nullable to enable, out to name, and warnings are errors."""
    upstream = _with_defaults(kwargs)
    upstream.setdefault("out", name)
    dx_wrap(name, _csharp_library, _csharp_library_forward, srcs, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = csharp_tfm_forward_kwargs(name, upstream), **kwargs)

def csharp_binary(name, *, srcs = None, visibility = None, upstream_visibility = None, **kwargs):
    """Binary with target_frameworks net10.0 and nullable enable; warnings as errors follow the repo config."""
    upstream = _with_defaults(kwargs)
    dx_wrap_binary(name, _csharp_binary, _csharp_binary_forward, srcs, visibility = visibility, upstream_visibility = upstream_visibility, upstream_kwargs = upstream, extra_forward_kwargs = csharp_tfm_forward_kwargs(name, upstream), **kwargs)

def csharp_test(name, *, srcs = None, visibility = None, **kwargs):
    """Test with target_frameworks net10.0, nullable enable, warnings as errors following the repo config, size small; srcs required."""
    if srcs == None:
        fail("csharp_test //" + native.package_name() + ":" + name + " needs srcs")
    upstream = _with_defaults(kwargs)
    dx_wrap_test(name, _csharp_test, _csharp_forward_test, srcs, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = csharp_tfm_forward_kwargs(name, upstream), **kwargs)

def csharp_bench(name, *, srcs, deps = None, tags = None, **kwargs):
    """A csharp_test that runs the [Benchmark] classes in srcs with BenchmarkDotNet and writes dx-bench.json."""
    csharp_test(
        name = name,
        srcs = srcs + [Label("//csharp/private:BenchMain.cs")],
        deps = (deps or []) + BENCHMARKDOTNET,
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs)
    )

def csharp_fuzz_test(name, *, srcs, deps = None, visibility = None, tags = None, **kwargs):
    """A SharpFuzz harness plus a `<name>_run` runner for `dx fuzz`."""
    sharpfuzz_fuzz(name, csharp_binary, srcs, deps, visibility, tags, kwargs)
