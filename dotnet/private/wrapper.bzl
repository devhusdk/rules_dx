"""Forward specs, defaults and target framework fan-out shared by the C# and F# wrappers."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo", "DotnetAssemblyRuntimeInfo", "DotnetBinaryInfo", "StaticWebAssetsInfo")
load("//core:wrapper.bzl", "dx_forward_spec", "dx_lcov_merger_attr", "dx_setdefaults", "dx_warnings_as_errors")
load("//core/modules:versions.bzl", "DOTNET_FRAMEWORK")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//dotnet/private/coverage:coverage.bzl", "dx_dotnet_coverage_aspect", "dx_dotnet_coverage_attrs", "dx_dotnet_coverage_tools", "dx_dotnet_test_coverage")

visibility(["//csharp/private", "//dotnet/tests", "//fsharp/private"])

_ASSEMBLY_PROVIDERS = [DotnetAssemblyCompileInfo, DotnetAssemblyRuntimeInfo]
_PROGRAM_PROVIDERS = _ASSEMBLY_PROVIDERS + [DotnetBinaryInfo, StaticWebAssetsInfo]

def _tfm_split_impl(_settings, attr):
    return {tfm: {"@rules_dotnet//dotnet:target_framework": tfm} for tfm in attr.dx_target_frameworks}

_tfm_split = transition(
    implementation = _tfm_split_impl,
    inputs = [],
    outputs = ["@rules_dotnet//dotnet:target_framework"],
)

_TFM_ATTRS = {
    "dx_target_frameworks": attr.string_list(
        doc = "Every target framework the upstream declares; the compiler checks each one.",
    ),
    "dx_tfm_variants": attr.label(
        cfg = _tfm_split,
        doc = "The upstream once per declared target framework; only the compiler aspects read it.",
    ),
}

def dotnet_library_forward_spec(extra_attrs = {}):
    """Returns the forward spec of one .NET library wrapper."""
    return dx_forward_spec(
        provides = _ASSEMBLY_PROVIDERS + [DefaultInfo, InstrumentedFilesInfo, QualitySourcesInfo],
        required_providers = [(DotnetAssemblyCompileInfo, "DotnetAssemblyCompileInfo"), (DotnetAssemblyRuntimeInfo, "DotnetAssemblyRuntimeInfo")],
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        quiet_providers = [StaticWebAssetsInfo],
        extra_attrs = extra_attrs | _TFM_ATTRS,
        runtime = "besteffort",
        instrument_srcs = True,
    )

def dotnet_binary_forward_spec(extra_attrs = {}):
    """Returns the forward spec of one .NET binary wrapper."""
    return dx_forward_spec(
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs | _TFM_ATTRS,
        quiet_providers = _PROGRAM_PROVIDERS,
    )

def dotnet_test_forward_spec(extra_attrs = {}):
    """Returns the forward spec of one .NET test wrapper, which runs under coverlet for coverage."""
    return dx_forward_spec(
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs | _TFM_ATTRS | dx_lcov_merger_attr() | dx_dotnet_coverage_attrs(),
        quiet_providers = _PROGRAM_PROVIDERS,
        upstream_aspects = [dx_dotnet_coverage_aspect],
        coverage_providers = dx_dotnet_test_coverage,
        coverage_tools = dx_dotnet_coverage_tools(),
    )

def dotnet_with_defaults(name, kwargs):
    """Returns kwargs with default target_frameworks, root_namespace after the target the user wrote and warnings as errors, and internals_visible_to matching wrapped binaries and tests by target name."""
    rest, warnings_as_errors = dx_warnings_as_errors(kwargs, True, False)
    friends = rest.get("internals_visible_to")
    if type(friends) == "list":
        upstream = []
        for friend in friends:
            assembly, comma, key = friend.partition(",")
            upstream.append(assembly + "_upstream" + comma + key)
        rest = rest | {"internals_visible_to": friends + upstream}
    return dx_setdefaults(rest, {"root_namespace": name.replace(" ", "_"), "target_frameworks": [DOTNET_FRAMEWORK], "treat_warnings_as_errors": warnings_as_errors})

def dotnet_content_root(kwargs):
    """Returns kwargs with DOTNET_CONTENTROOT in env, so a binary with content_files or static_web_assets finds them beside its assembly from any working directory; the caller's own value wins."""
    env = kwargs.get("env") or {}
    if not (kwargs.get("content_files") or kwargs.get("static_web_assets")) or type(env) != "dict":
        return kwargs
    return kwargs | {"env": {"DOTNET_CONTENTROOT": "."} | env}

def dotnet_test_with_defaults(name, kwargs):
    """Returns dotnet_with_defaults(name, kwargs) with the startup hook that fails an xUnit or NUnit test without a test case."""
    return dx_setdefaults(dotnet_with_defaults(name, kwargs), {"startup_hook": Label("//dotnet/private/empty_test_hook:dx_empty_test_hook")})

def dotnet_test_main(kind, name, runner, mains):
    """Returns the sources that start the tests with runner, one of the keys of mains or None, and the rejection for a bad runner."""
    if runner == None:
        return [], None
    if type(runner) != "string" or runner not in mains:
        return [], "{} //{}:{} runner must be {}, got {}.".format(
            kind,
            native.package_name(),
            name,
            " or ".join(['"' + known + '"' for known in mains]),
            repr(runner),
        )
    return [mains[runner]], None

def dotnet_tfm_forward_kwargs(name, kwargs):
    """Returns the forwarder kwargs that check the upstream once per declared target framework."""
    frameworks = kwargs.get("target_frameworks", None)
    if type(frameworks) != "list" or len(frameworks) < 2:
        return {}
    return {
        "dx_target_frameworks": frameworks,
        "dx_tfm_variants": ":" + name + "_upstream",
    }
