"""Analysis tests that a dx_quality_tool and a check_helper build one target for every subject configuration."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_go//go/private/rules:transition.bzl", "go_transition")
load("@rules_py//py/private:transitions.bzl", "any_dep_group_transition")
load("//core/testing:defs.bzl", "target_test")
load(":quality_tool.bzl", "DxQualityToolInfo", "quality_tool_single_file")

visibility(["//core/quality/tests"])

_ToolFilesInfo = provider(
    doc = "The file one wrapper resolves to from a plain subject and from one with settings of its language.",
    fields = {"carried": "File path from the subject with settings.", "plain": "File path from the plain subject."},
)

def _tool_subjects_impl(ctx):
    carried = ctx.attr.carried_tool
    carried = carried[0] if type(carried) == "list" else carried
    return [_ToolFilesInfo(
        carried = quality_tool_single_file(carried, "probe").path,
        plain = quality_tool_single_file(ctx.attr.tool, "probe").path,
    )]

def _tool_subjects_attrs(subject_transition):
    return {
        "carried_tool": attr.label(cfg = subject_transition, providers = [DxQualityToolInfo], mandatory = True, doc = "The wrapper, reached through the transition of the subject."),
        "tool": attr.label(providers = [DxQualityToolInfo], mandatory = True, doc = "The wrapper, reached from the plain configuration."),
    }

_go_subjects = rule(
    implementation = _tool_subjects_impl,
    doc = "Reaches one wrapper as a quality aspect does from a plain subject and from a go_binary with pure = \"on\".",
    attrs = _tool_subjects_attrs(go_transition) | {
        "pure": attr.string(default = "on", doc = "Read by go_transition on carried_tool."),
    },
)

_python_subjects = rule(
    implementation = _tool_subjects_impl,
    doc = "Reaches one wrapper as a quality aspect does from a plain subject and from a Python check.",
    attrs = _tool_subjects_attrs(any_dep_group_transition) | {
        "dep_group": attr.string(doc = "Read by any_dep_group_transition on carried_tool."),
    },
)

def _same_tool_impl(env, target):
    files = target[_ToolFilesInfo]
    asserts.equals(env, files.plain, files.carried, "a subject with settings of its language reaches the target built for every other subject")

_same_tool_test = target_test(_same_tool_impl)

def quality_tool_analysis_tests(name, tool, helper):
    """Declares the tests that a pure Go subject shares the tool, and a Python check the helper, of a plain subject, and the suite name of them."""
    subjects = {
        "any_dep_group": (_python_subjects, helper, {}),
        "one_dep_group": (_python_subjects, helper, {"dep_group": "probe"}),
        "pure_go": (_go_subjects, tool, {}),
    }
    for subject, (subjects_rule, wrapper, attrs) in subjects.items():
        subjects_rule(
            name = "{}_{}_subjects".format(name, subject),
            carried_tool = wrapper,
            testonly = True,
            tool = wrapper,
            **attrs,
        )
        _same_tool_test(
            name = "{}_{}".format(name, subject),
            size = "small",
            target_under_test = ":{}_{}_subjects".format(name, subject),
        )
    native.test_suite(name = name, tests = [":{}_{}".format(name, subject) for subject in subjects])
