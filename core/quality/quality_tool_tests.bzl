"""Analysis tests that a dx_quality_tool and a check_helper build one target for every subject configuration."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@rules_go//go/private/rules:transition.bzl", "go_transition")
load("@rules_py//py/private:transitions.bzl", "any_dep_group_transition")
load("@rules_scala_config//:config.bzl", "SCALA_VERSION", "SCALA_VERSIONS")
load("//core/testing:defs.bzl", "target_test")
load(":quality_tool.bzl", "DxQualityToolInfo", "quality_tool_single_file")

visibility(["//core/quality/tests"])

_SCALA_SETTING = str(Label("@rules_scala_config//:scala_version"))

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

def _other_scala_transition_impl(_settings, _attr):
    return {_SCALA_SETTING: [version for version in SCALA_VERSIONS if version != SCALA_VERSION][0]}

_other_scala_transition = transition(
    implementation = _other_scala_transition_impl,
    inputs = [],
    outputs = [_SCALA_SETTING],
)

_scala_subjects = rule(
    implementation = _tool_subjects_impl,
    doc = "Reaches one wrapper as a quality aspect does from a plain subject and from a target of another Scala version.",
    attrs = _tool_subjects_attrs(_other_scala_transition),
)

def _same_tool_impl(env, target):
    files = target[_ToolFilesInfo]
    asserts.equals(env, files.plain, files.carried, "a subject with settings of its language reaches the target built for every other subject")

_same_tool_test = target_test(_same_tool_impl)

def _own_tool_impl(env, target):
    files = target[_ToolFilesInfo]
    asserts.true(env, files.plain != files.carried, "a subject of another Scala version reaches a target built for that version")

_own_tool_test = target_test(_own_tool_impl)

def quality_tool_analysis_tests(name, tool, shared, own):
    """Declares the suite name of tests that subjects with settings of their language share the wrappers of a plain subject.

    Args:
        name: Name of the suite.
        tool: The dx_quality_tool that a pure Go subject shares.
        shared: The wrappers that subjects of every Scala version share, by test name.
        own: The wrappers that each Scala version has a build of, by test name.

    A Python check shares the wrappers of both shared and own.
    """
    wrappers = shared | own
    subjects = {
        "pure_go": (_go_subjects, tool, {}),
    } | {
        test: (_scala_subjects, wrapper, {})
        for test, wrapper in wrappers.items()
    } | {
        "any_dep_group_" + test: (_python_subjects, wrapper, {})
        for test, wrapper in wrappers.items()
    } | {
        "one_dep_group_" + test: (_python_subjects, wrapper, {"dep_group": "probe"})
        for test, wrapper in wrappers.items()
    }
    for subject, (subjects_rule, wrapper, attrs) in subjects.items():
        subjects_rule(
            name = "{}_{}_subjects".format(name, subject),
            carried_tool = wrapper,
            testonly = True,
            tool = wrapper,
            **attrs,
        )
        same_or_own_test = _own_tool_test if subject in own else _same_tool_test
        same_or_own_test(
            name = "{}_{}".format(name, subject),
            size = "small",
            target_under_test = ":{}_{}_subjects".format(name, subject),
        )
    native.test_suite(name = name, tests = [":{}_{}".format(name, subject) for subject in subjects])
