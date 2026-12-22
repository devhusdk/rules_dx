"""Subjects that report a platform_select value on the platform they build for."""

load("//core:wrapper.bzl", "dx_forward_spec", "dx_language_spec", "dx_library_forward_rule", "dx_wrap")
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
    dx_language_spec(what = "moved_subject", quality_specs = [], allow_files = False, wasm = True),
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
