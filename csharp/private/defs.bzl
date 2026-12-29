"""Minimal C# wrappers."""

load("@rules_dotnet//dotnet:defs.bzl", _csharp_binary = "csharp_binary", _csharp_library = "csharp_library", _csharp_test = "csharp_test")
load("//core:entry.bzl", "dx_require_srcs")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_language_spec", "dx_library_forward_rule", "dx_setdefaults", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//dotnet/private:benchmarkdotnet.bzl", "BENCHMARKDOTNET")
load("//dotnet/private:sharpfuzz.bzl", "sharpfuzz_fuzz")
load("//dotnet/private:wrapper.bzl", "dotnet_binary_forward_spec", "dotnet_content_root", "dotnet_library_forward_spec", "dotnet_test_forward_spec", "dotnet_test_main", "dotnet_test_with_defaults", "dotnet_tfm_forward_kwargs", "dotnet_with_defaults")
load("//tools/docs/dotnet:aspect.bzl", "DOTNET_DOCS_ATTRS", "dotnet_library_docs")
load(":checks.bzl", "CSHARP_CHECKS", "CSHARP_SOURCE_SPECS")

visibility(["//csharp"])

_CSHARP = dx_language_spec(what = "csharp_*", quality_specs = CSHARP_SOURCE_SPECS, allow_files = [".cs", ".cshtml", ".css", ".razor"])

_csharp_library_forward = dx_library_forward_rule(_CSHARP, dotnet_library_forward_spec(DOTNET_DOCS_ATTRS))

_csharp_forward_binary = dx_executable_forward_rule(_CSHARP, "executable", dotnet_binary_forward_spec())

_csharp_forward_test = dx_executable_forward_rule(_CSHARP, "test", dotnet_test_forward_spec())

def _with_defaults(name, kwargs, dotnet_defaults = dotnet_with_defaults):
    """Returns kwargs with the shared .NET defaults, nullable reference types on and no documentation file, for which the compiler would check the XML comments."""
    return dx_setdefaults(dotnet_defaults(name, kwargs), {"generate_documentation_file": False, "nullable": "enable"})

_TEST_MAINS = {
    "nunit": Label("//csharp/private:NUnitMain.cs"),
    "xunit": Label("//csharp/private:XunitMain.cs"),
    "xunit_v2": Label("//csharp/private:XunitV2Main.cs"),
}

def csharp_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over csharp_library; target_frameworks defaults to the framework of the pinned SDK, nullable to enable, out to name, and warnings are errors."""
    upstream = _with_defaults(name, kwargs)
    upstream.setdefault("out", name)
    dx_wrap(name, _csharp_library, _csharp_library_forward, srcs, checks = CSHARP_CHECKS, outputs = {"docs": dotnet_library_docs}, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = dotnet_tfm_forward_kwargs(name, upstream), **kwargs)

def csharp_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Binary with the framework of the pinned SDK and nullable enable; warnings as errors follow the repo config."""
    kwargs = dotnet_content_root(kwargs)
    upstream = _with_defaults(name, kwargs)
    dx_wrap_binary(name, _csharp_binary, _csharp_forward_binary, srcs, checks = CSHARP_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = dotnet_tfm_forward_kwargs(name, upstream), **kwargs)

def csharp_test(name, *, srcs = None, runner = None, visibility = None, **kwargs):
    """Test with the framework of the pinned SDK, nullable enable, warnings as errors following the repo config, size small; srcs required. runner nunit, xunit or xunit_v2 adds the Main that runs the tests."""
    dx_require_srcs("csharp_test", name, srcs)
    main, rejection = dotnet_test_main("csharp_test", name, runner, _TEST_MAINS)
    if rejection != None:
        fail(rejection)
    srcs = srcs + main
    upstream = _with_defaults(name, kwargs, dotnet_test_with_defaults)
    dx_wrap_test(name, _csharp_test, _csharp_forward_test, srcs, checks = CSHARP_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = dotnet_tfm_forward_kwargs(name, upstream), **kwargs)

def csharp_bench(name, *, srcs, deps = None, tags = None, **kwargs):
    """A csharp_test that runs the [Benchmark] classes in srcs with BenchmarkDotNet and writes dx-bench.json."""
    csharp_test(
        name = name,
        srcs = srcs + [Label("//csharp/private:BenchMain.cs")],
        deps = (deps or []) + BENCHMARKDOTNET,
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )

def csharp_fuzz_test(name, *, srcs, deps = None, visibility = None, tags = None, **kwargs):
    """A SharpFuzz harness plus a `<name>_run` runner for `dx fuzz`."""
    sharpfuzz_fuzz(name, csharp_binary, srcs, deps, visibility, tags, kwargs)
