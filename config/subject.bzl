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
        "_python_version": attr.label(default = "//config:python_version"),
        "_workspace": attr.label(default = "//config:workspace"),
    },
)

def _exec_settings_subject_impl(ctx):
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "exec_families": ";".join(ctx.attr._exec_families[BuildSettingInfo].value),
            "exec_prebuilt": ctx.attr._probe[DxSubjectInfo].fields["prebuilt"],
            "exec_python_version": ctx.attr._probe[DxSubjectInfo].fields["python_version"],
            "exec_workspace": ctx.attr._probe[DxSubjectInfo].fields["workspace"],
        }),
    ]

def _own_settings_impl(_settings, attr):
    return {"//config:families": attr.families, "//config:prebuilt": attr.prebuilt}

_own_settings = transition(
    implementation = _own_settings_impl,
    inputs = [],
    outputs = ["//config:families", "//config:prebuilt"],
)

exec_settings_subject = rule(
    implementation = _exec_settings_subject_impl,
    doc = "Analysis subject reporting the settings seen in the exec configuration of a target that sets its own families and prebuilt values.",
    cfg = _own_settings,
    attrs = {
        "families": attr.string_list(mandatory = True, doc = "The //config:families value of the subject's own configuration."),
        "prebuilt": attr.bool(mandatory = True, doc = "The //config:prebuilt value of the subject's own configuration."),
        "_exec_families": attr.label(cfg = "exec", default = "//config:families"),
        "_probe": attr.label(cfg = "exec", default = "//config:settings_under_test"),
    },
)
