"""Minimal F# wrappers."""

load("@rules_dotnet//dotnet:defs.bzl", _fsharp_binary = "fsharp_binary", _fsharp_library = "fsharp_library", _fsharp_test = "fsharp_test")
load("//core:entry.bzl", "dx_require_srcs")
load("//core:fuzz_bench.bzl", "merge_tags", "with_default_size")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_language_spec", "dx_library_forward_rule", "dx_wrap", "dx_wrap_binary", "dx_wrap_test")
load("//dotnet/private:benchmarkdotnet.bzl", "BENCHMARKDOTNET")
load("//dotnet/private:sharpfuzz.bzl", "sharpfuzz_fuzz")
load("//dotnet/private:wrapper.bzl", "dotnet_binary_forward_spec", "dotnet_content_root", "dotnet_library_forward_spec", "dotnet_test_forward_spec", "dotnet_test_main", "dotnet_test_with_defaults", "dotnet_tfm_forward_kwargs", "dotnet_with_defaults")
load("//tools/docs/dotnet:aspect.bzl", "DOTNET_DOCS_ATTRS", "dotnet_library_docs")
load(":checks.bzl", "FSHARP_CHECKS", "FSHARP_SOURCE_SPECS")
load(":kwargs.bzl", "fsharp_with_core")

visibility(["//fsharp"])

_DX_FSHARP_CONTEXT_ATTRS = {
    "defines": attr.string_list(doc = "User compile symbols of the target."),
    "langversion": attr.string(doc = "F# language version of the target."),
    "target_frameworks": attr.string_list(doc = "Target frameworks of the target."),
    "_target_framework": attr.label(default = "@rules_dotnet//dotnet:target_framework", doc = "Incoming target framework setting."),
}

_FSHARP = dx_language_spec(what = "fsharp_*", quality_specs = FSHARP_SOURCE_SPECS, allow_files = [".fs", ".fsi"])

_fsharp_library_forward = dx_library_forward_rule(_FSHARP, dotnet_library_forward_spec(_DX_FSHARP_CONTEXT_ATTRS | DOTNET_DOCS_ATTRS))

_fsharp_forward_binary = dx_executable_forward_rule(_FSHARP, "executable", dotnet_binary_forward_spec(_DX_FSHARP_CONTEXT_ATTRS))

_fsharp_forward_test = dx_executable_forward_rule(_FSHARP, "test", dotnet_test_forward_spec(_DX_FSHARP_CONTEXT_ATTRS))

def _forward_kwargs(name, upstream):
    return dotnet_tfm_forward_kwargs(name, upstream) | {
        "defines": upstream.get("defines"),
        "langversion": upstream.get("langversion"),
        "target_frameworks": upstream["target_frameworks"],
    }

_TEST_MAINS = {
    "nunit": Label("//fsharp/private:NUnitMain.fs"),
    "xunit": Label("//fsharp/private:XunitMain.fs"),
    "xunit_v2": Label("//fsharp/private:XunitV2Main.fs"),
}

def fsharp_library(name, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over fsharp_library; srcs compile in list order and out defaults to name."""
    kwargs = fsharp_with_core(kwargs)
    upstream = dotnet_with_defaults(name, kwargs)
    upstream.setdefault("out", name)
    dx_wrap(name, _fsharp_library, _fsharp_library_forward, srcs, checks = FSHARP_CHECKS, outputs = {"docs": dotnet_library_docs}, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = _forward_kwargs(name, upstream), **kwargs)

def fsharp_binary(name, *, srcs = None, visibility = None, **kwargs):
    """Minimal wrapper over fsharp_binary; srcs compile in list order."""
    kwargs = fsharp_with_core(dotnet_content_root(kwargs))
    upstream = dotnet_with_defaults(name, kwargs)
    dx_wrap_binary(name, _fsharp_binary, _fsharp_forward_binary, srcs, checks = FSHARP_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = _forward_kwargs(name, upstream), **kwargs)

def fsharp_test(name, *, srcs = None, runner = None, visibility = None, **kwargs):
    """Minimal wrapper over fsharp_test; srcs compile in list order. runner nunit, xunit or xunit_v2 adds the entry point that runs the tests."""
    kwargs = fsharp_with_core(kwargs)
    dx_require_srcs("fsharp_test", name, srcs)
    main, rejection = dotnet_test_main("fsharp_test", name, runner, _TEST_MAINS)
    if rejection != None:
        fail(rejection)
    srcs = srcs + main
    upstream = dotnet_test_with_defaults(name, kwargs)
    dx_wrap_test(name, _fsharp_test, _fsharp_forward_test, srcs, checks = FSHARP_CHECKS, visibility = visibility, upstream_kwargs = upstream, extra_forward_kwargs = _forward_kwargs(name, upstream), **kwargs)

def fsharp_bench(name, *, srcs, deps = None, tags = None, **kwargs):
    """An fsharp_test that runs the [<Benchmark>] classes in srcs with BenchmarkDotNet and writes dx-bench.json."""
    fsharp_test(
        name = name,
        srcs = srcs + [Label("//fsharp/private:BenchMain.fs")],
        deps = (deps or []) + BENCHMARKDOTNET,
        tags = merge_tags(tags, "dx-bench"),
        **with_default_size(kwargs),
    )

def fsharp_fuzz_test(name, *, srcs, deps = None, visibility = None, tags = None, **kwargs):
    """A SharpFuzz harness plus a `<name>_run` runner for `dx fuzz`."""
    sharpfuzz_fuzz(name, fsharp_binary, srcs, deps, visibility, tags, kwargs)
