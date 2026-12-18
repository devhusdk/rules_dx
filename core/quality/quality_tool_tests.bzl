"""Analysis tests that a dx_quality_tool builds one tool for every subject configuration."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_go//go/private/rules:transition.bzl", "go_transition")
load("//core/private/testing:defs.bzl", "target_test")
load(":quality_tool.bzl", "DxQualityToolInfo", "quality_tool_single_file")

visibility(["//core/quality/tests"])

_ToolFilesInfo = provider(
    doc = "The file one dx_quality_tool resolves to from a plain and from a pure Go subject.",
    fields = {"plain": "File path from the plain subject.", "pure": "File path from the pure Go subject."},
)

def _tool_subjects_impl(ctx):
    pure = ctx.attr.pure_subject_tool
    pure = pure[0] if type(pure) == "list" else pure
    return [_ToolFilesInfo(
        plain = quality_tool_single_file(ctx.attr.tool, "probe").path,
        pure = quality_tool_single_file(pure, "probe").path,
    )]

_tool_subjects = rule(
    implementation = _tool_subjects_impl,
    doc = "Reaches one dx_quality_tool as a quality aspect does from a plain subject and from a go_binary with pure = \"on\".",
    attrs = {
        "pure": attr.string(default = "on", doc = "Read by go_transition on pure_subject_tool."),
        "pure_subject_tool": attr.label(cfg = go_transition, providers = [DxQualityToolInfo], mandatory = True, doc = "The tool, reached through go_transition."),
        "tool": attr.label(providers = [DxQualityToolInfo], mandatory = True, doc = "The tool, reached from the plain configuration."),
    },
)

def _same_tool_impl(env, target):
    files = target[_ToolFilesInfo]
    asserts.equals(env, files.plain, files.pure, "a pure Go subject reaches the tool built for every other subject")

_same_tool_test = target_test(_same_tool_impl)

def quality_tool_analysis_tests(name, tool):
    """Instantiates the test that a pure Go subject shares the tool of a plain one."""
    _tool_subjects(
        name = name + "_subjects",
        pure_subject_tool = tool,
        testonly = True,
        tool = tool,
    )
    _same_tool_test(
        name = name,
        size = "small",
        target_under_test = ":" + name + "_subjects",
    )
