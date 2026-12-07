"""Subjects whose transition output must match for plain and select() values."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@with_cfg.bzl", "with_cfg")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _probe_impl(ctx):
    return [
        DefaultInfo(),
        DxSubjectInfo(fields = {"value": ctx.attr._flag[BuildSettingInfo].value}),
    ]

_probe = rule(
    implementation = _probe_impl,
    attrs = {"_flag": attr.label(default = "//patches/with_cfg:flag")},
)

def _platform_probe_impl(ctx):
    return [
        DefaultInfo(),
        DxSubjectInfo(fields = {"platform": str(ctx.fragments.platform.platform)}),
    ]

_platform_probe = rule(
    implementation = _platform_probe_impl,
    fragments = ["platform"],
)

_plain = with_cfg(_probe).set(Label("//patches/with_cfg:flag"), "set").build()[0]
_selected = with_cfg(_probe).set(
    Label("//patches/with_cfg:flag"),
    select({"//conditions:default": "set"}),
).build()[0]

def _platform_probe_macro(name, **kwargs):
    _platform_probe(name = name, **kwargs)

_mixed_labels, mixed_labels_alias = with_cfg(_platform_probe_macro, extra_providers = [DxSubjectInfo]).set(
    "platforms",
    [Label("//patches/with_cfg:mixed_first"), ":mixed_second"],
).build()

def fixed_values_subjects(name_prefix):
    """Declares one probe per value form and returns their labels."""
    _plain(name = name_prefix + "_plain", testonly = True)
    _selected(name = name_prefix + "_select", testonly = True)
    _mixed_labels(name = name_prefix + "_mixed_labels", testonly = True)
    return [":" + name_prefix + suffix for suffix in ["_plain", "_select", "_mixed_labels"]]
