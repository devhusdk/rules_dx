"""Checks the erlc aspect's escript attribute resolves on a platform with no OTP cell."""

load("//core/private/testing:defs.bzl", "starlark_test")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")

def _move_impl(_settings, _attr):
    return {"//command_line_option:platforms": [str(Label("//platforms:macos_x86_64"))]}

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
    attrs = {"tool": attr.label(executable = True, cfg = "target", mandatory = True)},
)

def escript_stub_tests(name, size):
    """Analyzes the aspect's escript label on macos_x86_64, which has no OTP cell."""
    _tool_subject(name = name + "_subject", tool = "//erlang/private/tools:escript_or_stub")
    label = "//erlang/tests:" + name + "_subject"
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":" + name + "_subject"],
        expected_observations = "\n".join([
            "subject " + label,
            "field runnable=True",
            "aspect_field aspect_seen=True",
            "aspect_field field_count=1",
            "aspect_field has_subject=True",
            "aspect_field subject_label=" + label,
            "aspect_field transitive_count=0",
        ]),
    )
