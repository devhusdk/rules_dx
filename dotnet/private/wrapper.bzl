"""Forward specs, defaults and target framework fan-out shared by the C# and F# wrappers."""

load("@rules_dotnet//dotnet/private:providers.bzl", "DotnetAssemblyCompileInfo", "DotnetAssemblyRuntimeInfo")
load("//core:platform.bzl", "moved_platform_transition")
load("//core:wrapper.bzl", "dx_forward_spec", "dx_lcov_merger_attr", "dx_setdefaults", "dx_warnings_as_errors")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//dotnet/private/coverage:coverage.bzl", "dx_dotnet_coverage_aspect", "dx_dotnet_coverage_attrs", "dx_dotnet_coverage_tools", "dx_dotnet_test_coverage")
load("//tools/platforms:defs.bzl", "moved_host_platform")

visibility(["//csharp/private", "//dotnet/tests", "//fsharp/private"])

_ASSEMBLY_PROVIDERS = [DotnetAssemblyCompileInfo, DotnetAssemblyRuntimeInfo]

_PLATFORMS = "//command_line_option:platforms"

_RID = "@rules_dotnet//dotnet:rid"

_HOST_RID = "@rules_dotnet//dotnet/private/transitions:host_rid"

_UNSET_RID = "base"

_RID_OS = {"linux": "linux", "macos": "osx", "windows": "win"}

_RID_CPU = {"arm64": "arm64", "x86_64": "x64"}

_RIDS = {
    str(label): _RID_OS[PLATFORMS[name]["os"]] + "-" + _RID_CPU[PLATFORMS[name]["cpu"]]
    for name in HOST_PLATFORMS
    for label in [Label("//tools/platforms:" + name), moved_host_platform(name)]
}

def _target_rid(settings, _attr, moved):
    """Returns the runtime identifier of the target platform, or leaves it unset for the host's, which rules_dotnet defaults to."""
    platform = str((moved or settings[_PLATFORMS] or [""])[0])
    rid = _RIDS.get(platform, settings[_HOST_RID])
    if settings[_RID] != _UNSET_RID or rid == settings[_HOST_RID]:
        return {_RID: settings[_RID]}
    return {_RID: rid}

_dotnet_transition = moved_platform_transition(_target_rid, inputs = [_RID, _HOST_RID], outputs = [_RID])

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
        extra_attrs = extra_attrs | _TFM_ATTRS,
        runtime = "besteffort",
        instrument_srcs = True,
    )

def dotnet_binary_forward_spec(extra_attrs = {}):
    """Returns the forward spec of one .NET binary wrapper."""
    return dx_forward_spec(
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs | _TFM_ATTRS,
        quiet_providers = _ASSEMBLY_PROVIDERS,
        cfg = _dotnet_transition,
    )

def dotnet_test_forward_spec(extra_attrs = {}):
    """Returns the forward spec of one .NET test wrapper, which runs under coverlet for coverage."""
    return dx_forward_spec(
        upstream_providers = [_ASSEMBLY_PROVIDERS],
        extra_attrs = extra_attrs | _TFM_ATTRS | dx_lcov_merger_attr() | dx_dotnet_coverage_attrs(),
        quiet_providers = _ASSEMBLY_PROVIDERS,
        cfg = _dotnet_transition,
        upstream_aspects = [dx_dotnet_coverage_aspect],
        coverage_providers = dx_dotnet_test_coverage,
        coverage_tools = dx_dotnet_coverage_tools(),
    )

def dotnet_with_defaults(kwargs):
    """Returns kwargs with default target_frameworks and warnings as errors, and internals_visible_to matching wrapped binaries and tests by target name."""
    rest, warnings_as_errors = dx_warnings_as_errors(kwargs, True, False)
    friends = rest.get("internals_visible_to")
    if type(friends) == "list":
        upstream = []
        for friend in friends:
            assembly, comma, key = friend.partition(",")
            upstream.append(assembly + "_upstream" + comma + key)
        rest = rest | {"internals_visible_to": friends + upstream}
    return dx_setdefaults(rest, {"target_frameworks": ["net10.0"], "treat_warnings_as_errors": warnings_as_errors})

def dotnet_tfm_forward_kwargs(name, kwargs):
    """Returns the forwarder kwargs that check the upstream once per declared target framework."""
    frameworks = kwargs.get("target_frameworks", None)
    if type(frameworks) != "list" or len(frameworks) < 2:
        return {}
    return {
        "dx_target_frameworks": frameworks,
        "dx_tfm_variants": ":" + name + "_upstream",
    }
