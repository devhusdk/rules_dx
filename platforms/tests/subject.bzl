"""Subjects that report a platform_select value on the platform they build for, the configurations their deps build in, or the constraints that keep a library from building."""

load("//core:platform.bzl", "PLATFORMS_ATTRS", "moved_platform_transition")
load("//core:wrapper.bzl", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_platform_kwargs", "dx_wrap")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _value_impl(ctx):
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"value": ctx.attr.value})]

_value_upstream = rule(
    implementation = _value_impl,
    doc = "Reports its value attr.",
    attrs = {"value": attr.string(doc = "A platform_select value.")},
)

_value_forward = dx_library_forward_rule(
    dx_language_spec(what = "moved_subject", quality_specs = [], allow_files = False),
    dx_forward_spec(
        provides = [DefaultInfo, DxSubjectInfo, QualitySourcesInfo],
        required_providers = [(DxSubjectInfo, "DxSubjectInfo")],
        runtime = "besteffort",
    ),
)

def moved_subject(name, platforms, value):
    """Declares a wrapped library that reports value on the platform its platforms list picks."""
    dx_wrap(name, _value_upstream, _value_forward, platforms = platforms, value = value)

def _on_platform_impl(_settings, attr):
    return {"//command_line_option:platforms": [attr.platform]}

_on_platform = transition(
    implementation = _on_platform_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

platform_subject = rule(
    implementation = _value_impl,
    doc = "Reports its value attr, a platform_select, on the platform its platform attr names.",
    cfg = _on_platform,
    attrs = {
        "platform": attr.string(mandatory = True, doc = "Label of the platform to build on."),
        "value": attr.string(doc = "A platform_select value."),
    },
)

_BuildsInfo = provider(
    doc = "The configurations a target and its deps are built in.",
    fields = {"builds": "Depset of structs with the name, output directory and minimum iOS version of each build."},
)

_BUILD_ATTRS = {"deps": attr.label_list(providers = [_BuildsInfo], doc = "Targets whose builds are recorded too.")}

def _build_impl(ctx):
    minimum = ctx.fragments.apple.ios_minimum_os_flag
    own = struct(
        directory = ctx.bin_dir.path,
        ios = "unset" if minimum == None else str(minimum),
        name = ctx.label.name,
    )
    return [
        DefaultInfo(files = depset([])),
        _BuildsInfo(builds = depset([own], transitive = [dep[_BuildsInfo].builds for dep in ctx.attr.deps])),
    ]

build_leaf = rule(
    implementation = _build_impl,
    doc = "Records its builds without a transition.",
    attrs = _BUILD_ATTRS,
    fragments = ["apple"],
)

_build_library_forward = dx_library_forward_rule(
    dx_language_spec(what = "build_library", quality_specs = [], allow_files = False),
    dx_forward_spec(
        provides = [DefaultInfo, _BuildsInfo, QualitySourcesInfo],
        required_providers = [(_BuildsInfo, "_BuildsInfo")],
        runtime = "besteffort",
    ),
)

def build_library(name, **kwargs):
    """Declares a wrapped library that records its builds."""
    dx_wrap(name, build_leaf, _build_library_forward, **kwargs)

_build_app = rule(
    implementation = _build_impl,
    doc = "Records its builds below the transition of a wrapped binary or test.",
    cfg = moved_platform_transition(),
    attrs = _BUILD_ATTRS | PLATFORMS_ATTRS,
    fragments = ["apple"],
)

def build_app(name, deps, platforms = None, min_os = None):
    """Declares a target with the transition of a wrapped binary or test that records its builds."""
    _build_app(name = name, deps = deps, **dx_platform_kwargs({"min_os": min_os, "platforms": platforms}))

def _forks_impl(ctx):
    builds = depset(transitive = [dep[_BuildsInfo].builds for dep in ctx.attr.deps]).to_list()
    directories = {}
    for build in builds:
        directories.setdefault(build.name, {})[build.directory] = True
    forked = sorted([name for name, found in directories.items() if len(found) > 1])
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "forked": ",".join(forked) or "none",
            "ios": ",".join(sorted({build.ios: True for build in builds if build.name == ctx.attr.leaf})),
        }),
    ]

forks_subject = rule(
    implementation = _forks_impl,
    doc = "Reports the targets its deps build in more than one configuration, and the minimum iOS versions of one of them.",
    attrs = _BUILD_ATTRS | {"leaf": attr.string(mandatory = True, doc = "Name of the target whose minimum iOS versions are reported.")},
)

def _library_constraints_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {"value": ",".join([constraint.label.name for constraint in ctx.attr.constraints]) or "none"}),
    ]

_library_constraints = rule(
    implementation = _library_constraints_impl,
    doc = "Reports its constraints below the transition of a wrapped library.",
    cfg = moved_platform_transition(library = True),
    attrs = PLATFORMS_ATTRS | {"constraints": attr.label_list(doc = "The target_compatible_with of a wrapped library.")},
)

def _constraints_app_impl(ctx):
    return [DefaultInfo(files = depset([])), ctx.attr.library[DxSubjectInfo]]

_constraints_app = rule(
    implementation = _constraints_app_impl,
    doc = "Reports the constraints of a library below the transition of a wrapped binary or test.",
    cfg = moved_platform_transition(),
    attrs = PLATFORMS_ATTRS | {"library": attr.label(mandatory = True, providers = [DxSubjectInfo], doc = "The library that reports its constraints.")},
)

def library_constraints_subject(name, platforms, min_os, app_min_os = None):
    """Declares an app for platforms that reports the constraints a wrapped library with min_os gets below it."""
    kwargs = dx_platform_kwargs({"min_os": min_os})
    _library_constraints(name = name + "_library", constraints = kwargs.pop("target_compatible_with"), **kwargs)
    _constraints_app(name = name, library = ":" + name + "_library", **dx_platform_kwargs({"min_os": app_min_os, "platforms": platforms}))
