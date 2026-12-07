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

_plain = with_cfg(_probe).set(Label("//patches/with_cfg:flag"), "set").build()[0]
_selected = with_cfg(_probe).set(
    Label("//patches/with_cfg:flag"),
    select({"//conditions:default": "set"}),
).build()[0]

def fixed_values_subjects(name_prefix):
    """Declares one probe per value form and returns their labels."""
    _plain(name = name_prefix + "_plain", testonly = True)
    _selected(name = name_prefix + "_select", testonly = True)
    return [":" + name_prefix + "_plain", ":" + name_prefix + "_select"]
