"""Checks the tools of the erlc and elixirc aspects resolve on a platform with no OTP cell."""

load("//core/testing:defs.bzl", "starlark_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")
load("//erlang/private/quality:elixirc.bzl", "ElixircInfo", "elixirc_aspect")
load("//erlang/private/quality:erlc.bzl", "ErlcInfo", "erlc_aspect")

visibility("private")

def _move_impl(_settings, _attr):
    return {"//command_line_option:platforms": [str(Label("//tools/platforms:linux_riscv64"))]}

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
    doc = "Reports whether its tool is executable on linux_riscv64.",
    cfg = _move,
    attrs = {
        "tool": attr.label(executable = True, cfg = "target", mandatory = True),
        "_platform": attr.label(default = Label("//tools/platforms:linux_riscv64"), providers = [platform_common.PlatformInfo]),
    },
)

def _exec_move_impl(_settings, _attr):
    bare = str(Label("//tools/platforms:linux_riscv64"))
    return {
        "//command_line_option:extra_execution_platforms": [bare],
        "//command_line_option:host_platform": bare,
    }

_exec_move = transition(
    implementation = _exec_move_impl,
    inputs = [],
    outputs = ["//command_line_option:extra_execution_platforms", "//command_line_option:host_platform"],
)

def _aspect_subject_impl(ctx):
    result = ctx.attr.target
    return [DefaultInfo(files = depset([])), DxSubjectInfo(fields = {"elixirc_info": str(ElixircInfo in result), "erlc_info": str(ErlcInfo in result)})]

_aspect_subject = rule(
    implementation = _aspect_subject_impl,
    doc = "Applies erlc_aspect and elixirc_aspect to its target with linux_riscv64 as the exec platform.",
    attrs = {
        "target": attr.label(aspects = [erlc_aspect, elixirc_aspect], cfg = _exec_move, mandatory = True),
        "_platform": attr.label(default = Label("//tools/platforms:linux_riscv64"), providers = [platform_common.PlatformInfo]),
    },
)

def escript_stub_tests(name, size):
    """Analyzes the tools of both aspects on linux_riscv64, which has no OTP cell."""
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
            "field elixirc_info=False",
            "field erlc_info=False",
            "subject " + label,
            "field runnable=True",
        ]),
    )
