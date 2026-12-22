"""Forward specs and defaults shared by the C# and F# wrappers."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo", "DotnetAssemblyRuntimeInfo")
load("//core:wrapper.bzl", "dx_forward_spec", "dx_lcov_merger_attr", "dx_setdefaults", "dx_warnings_as_errors")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//dotnet/private/coverage:coverage.bzl", "dx_dotnet_coverage_aspect", "dx_dotnet_coverage_attrs", "dx_dotnet_test_coverage")

visibility(["//csharp/private", "//dotnet/tests", "//fsharp/private"])

_ASSEMBLY_PROVIDERS = [DotnetAssemblyCompileInfo, DotnetAssemblyRuntimeInfo]

def dotnet_library_forward_spec(extra_attrs):
    """Returns the forward spec of one .NET library wrapper."""
    return dx_forward_spec(
        provides = _ASSEMBLY_PROVIDERS + [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DotnetAssemblyCompileInfo, "DotnetAssemblyCompileInfo"), (DotnetAssemblyRuntimeInfo, "DotnetAssemblyRuntimeInfo")],
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs,
        runtime = "besteffort",
        instrument_srcs = True,
    )

def dotnet_binary_forward_spec(extra_attrs):
    """Returns the forward spec of one .NET binary wrapper."""
    return dx_forward_spec(
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs,
        optional_providers = _ASSEMBLY_PROVIDERS,
    )

def dotnet_test_forward_spec(extra_attrs):
    """Returns the forward spec of one .NET test wrapper, which runs under coverlet for coverage."""
    return dx_forward_spec(
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs | dx_lcov_merger_attr() | dx_dotnet_coverage_attrs(),
        optional_providers = _ASSEMBLY_PROVIDERS,
        upstream_aspects = [dx_dotnet_coverage_aspect],
        coverage_providers = dx_dotnet_test_coverage,
    )

def dotnet_with_defaults(kwargs):
    """Returns kwargs with default target_frameworks and warnings as errors."""
    rest, warnings_as_errors = dx_warnings_as_errors(kwargs, True, False)
    return dx_setdefaults(rest, {"target_frameworks": ["net10.0"], "treat_warnings_as_errors": warnings_as_errors})
