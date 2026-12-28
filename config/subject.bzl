"""Analysis subject exposing the canonical quality settings."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _settings_subject_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "prebuilt": str(ctx.attr._prebuilt[BuildSettingInfo].value),
            "python_version": ctx.attr._python_version[BuildSettingInfo].value,
            "workspace": str(ctx.attr._workspace.label),
        }),
    ]

settings_subject = rule(
    implementation = _settings_subject_impl,
    doc = "Analysis subject reporting the canonical quality settings.",
    attrs = {
        "_prebuilt": attr.label(default = "//config:prebuilt"),
        "_python_version": attr.label(default = "@rules_py//py/private/interpreter:python_version"),
        "_workspace": attr.label(default = "//config:workspace"),
    },
)

def _exec_settings_subject_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "exec_prebuilt": ctx.attr._probe[DxSubjectInfo].fields["prebuilt"],
            "exec_python_version": ctx.attr._probe[DxSubjectInfo].fields["python_version"],
            "exec_workspace": ctx.attr._probe[DxSubjectInfo].fields["workspace"],
        }),
    ]

def _prebuilt_transition_impl(_settings, attr):
    return {
        "//config:prebuilt": attr.prebuilt,
    }

_prebuilt_transition = transition(
    implementation = _prebuilt_transition_impl,
    inputs = [],
    outputs = [
        "//config:prebuilt",
    ],
)

exec_settings_subject = rule(
    implementation = _exec_settings_subject_impl,
    doc = "Analysis subject reporting the prebuilt and warning switches, workspace policy and Python version seen in the exec configuration of a target that sets both switches.",
    cfg = _prebuilt_transition,
    attrs = {
        "prebuilt": attr.bool(mandatory = True, doc = "The //config:prebuilt value of the subject's own configuration."),
        "_probe": attr.label(cfg = "exec", default = "//config:settings_under_test"),
    },
)
