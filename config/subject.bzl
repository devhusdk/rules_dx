"""Analysis subject exposing the canonical quality settings."""

load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")

visibility("private")

def _settings_subject_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "python_version": ctx.attr._python_version[BuildSettingInfo].value,
            "workspace": str(ctx.attr._workspace.label),
        }),
    ]

settings_subject = rule(
    implementation = _settings_subject_impl,
    doc = "Analysis subject reporting the canonical quality settings.",
    attrs = {
        "_python_version": attr.label(default = "//config:python_version"),
        "_workspace": attr.label(default = "//config:workspace"),
    },
)

def _exec_settings_subject_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "exec_python_version": ctx.attr._probe[DxSubjectInfo].fields["python_version"],
            "exec_workspace": ctx.attr._probe[DxSubjectInfo].fields["workspace"],
        }),
    ]

exec_settings_subject = rule(
    implementation = _exec_settings_subject_impl,
    doc = "Analysis subject reporting the workspace policy and Python version seen in the exec configuration.",
    attrs = {
        "_probe": attr.label(cfg = "exec", default = "//config:settings_under_test"),
    },
)
