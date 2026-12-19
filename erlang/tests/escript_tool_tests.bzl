"""Checks the erlc aspect's escript attribute resolves on a platform with no OTP cell."""

load("//core/private/testing:defs.bzl", "starlark_test")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")
load("//erlang/private/quality:erlc.bzl", "ErlcInfo", "erlc_aspect")

def _move_impl(_settings, _attr):
    return {"//command_line_option:platforms": [str(Label("//tools/platforms:macos_x86_64"))]}

_move = transition(
    implementation = _move_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _tool_subject_impl(ctx):
    runnable = ctx.attr.tool[DefaultInfo].files_to_run.executable != None
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"runnable": str(runnable)})]

_tool_subject = rule(
    implementation = _tool_subject_impl,
    doc = "Reports whether its tool is executable on macos_x86_64.",
    cfg = _move,
    attrs = {
        "tool": attr.label(executable = True, cfg = "target", mandatory = True),
        "_platform": attr.label(default = Label("//tools/platforms:macos_x86_64"), providers = [platform_common.PlatformInfo]),
    },
)

def _exec_move_impl(_settings, _attr):
    mac = str(Label("//tools/platforms:macos_x86_64"))
    return {
        "//command_line_option:extra_execution_platforms": [mac],
        "//command_line_option:host_platform": mac,
    }

_exec_move = transition(
    implementation = _exec_move_impl,
    inputs = [],
    outputs = ["//command_line_option:extra_execution_platforms", "//command_line_option:host_platform"],
)

def _aspect_subject_impl(ctx):
    result = ctx.attr.target
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"erlc_info": str(ErlcInfo in result)})]

_aspect_subject = rule(
    implementation = _aspect_subject_impl,
    doc = "Applies erlc_aspect to its target with macos_x86_64 as the exec platform.",
    attrs = {
        "target": attr.label(aspects = [erlc_aspect], cfg = _exec_move, mandatory = True),
        "_platform": attr.label(default = Label("//tools/platforms:macos_x86_64"), providers = [platform_common.PlatformInfo]),
    },
)

def escript_stub_tests(name, size):
    """Analyzes the aspect's escript label on macos_x86_64, which has no OTP cell."""
    _tool_subject(name = name + "_subject", testonly = True, tool = "//erlang/private/tools:escript_or_stub")
    native.filegroup(name = name + "_plain")
    _aspect_subject(name = name + "_aspect", testonly = True, target = ":" + name + "_plain")
    label = "//erlang/tests:" + name + "_subject"
    aspect_label = "//erlang/tests:" + name + "_aspect"
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":" + name + "_aspect", ":" + name + "_subject"],
        expected_observations = "\n".join([
            "subject " + aspect_label,
            "field erlc_info=False",
            "aspect_field aspect_seen=True",
            "aspect_field field_count=1",
            "aspect_field has_subject=True",
            "aspect_field subject_label=" + aspect_label,
            "aspect_field transitive_count=0",
            "subject " + label,
            "field runnable=True",
            "aspect_field aspect_seen=True",
            "aspect_field field_count=1",
            "aspect_field has_subject=True",
            "aspect_field subject_label=" + label,
            "aspect_field transitive_count=0",
        ]),
    )
