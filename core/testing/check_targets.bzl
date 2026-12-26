"""Tests of the check targets that the public macros of a language declare."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality:adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "uncovered_tools", "unneeded_tools")
load("//core/quality:families/text.bzl", _TEXT_TOOLS = "TOOLS")
load("//core/quality:real_core.bzl", "DxCheckToolsInfo")
load("//core/quality:sources.bzl", "CAPABILITIES")
load(":defs.bzl", "target_test")

visibility(["//..."])

def _check_tools(env, target):
    """Checks that the check can run every tool that a policy can select for the sources, and returns the DxCheckToolsInfo."""
    checked = target[DxCheckToolsInfo]
    families = {REAL_CLASS_TO_FAMILY[class_id]: True for class_id in checked.classes}
    asserts.true(env, families, "the checked target has no source that a quality tool knows")
    asserts.equals(env, [], uncovered_tools(env.ctx.attr.kind, families, checked.runs), "add the member of each tool to the checks of this macro")
    return checked

_KIND_ATTR = {"kind": attr.string(doc = "The kind of the check target.", mandatory = True)}

def _results_impl(env, target):
    checked = _check_tools(env, target)
    results = [
        env.ctx.attr.checked + "-real-" + env.ctx.attr.kind + checked.suffixes[family] + ".pb"
        for family in env.ctx.attr.families
    ]
    asserts.equals(env, sorted(results), sorted([f.basename for f in target[OutputGroupInfo].dx_results.to_list()]))

_results_test = target_test(_results_impl, attrs = _KIND_ATTR | {
    "checked": attr.string(doc = "The name of the target that the check reads.", mandatory = True),
    "families": attr.string_list(doc = "The families whose tools give results."),
})

def _tools_impl(env, target):
    checked = _check_tools(env, target)
    if env.ctx.attr.only_families:
        runs = {tool: classes for tool, classes in checked.runs.items() if tool not in _TEXT_TOOLS}
        asserts.equals(env, [], unneeded_tools(env.ctx.attr.only_families, runs), "these tools run on no source of the families")
    if env.ctx.attr.only_classes:
        idle = [
            tool
            for tool in checked.runs
            if not any([class_id in env.ctx.attr.only_classes for class_id in REAL_ADAPTERS[tool].get(env.ctx.attr.kind, [])])
        ]
        asserts.equals(env, [], sorted(idle), "the check loads these tools, which run on none of the classes")

_tools_test = target_test(_tools_impl, attrs = _KIND_ATTR | {
    "only_classes": attr.string_list(doc = "Rejects a tool that this kind of check runs on none of these classes. Empty accepts every tool."),
    "only_families": attr.string_list(doc = "Rejects a tool that runs on no source of these families, other than the text tools. Empty accepts every tool."),
})

def declared_check_kinds(owner):
    """Returns the kinds of check that the owner has a target for."""
    return [kind for kind in sorted(CAPABILITIES) if native.existing_rule(owner + "." + kind) != None]

def check_tools_tests(name, owner, only_families = [], only_classes = []):
    """Checks that each check target of the owner can run every tool a policy can select for its sources, and with only_families no tool of another family except the text tools, and with only_classes no tool that it runs on none of those classes. Returns the names of the tests."""
    tests = []
    for kind in declared_check_kinds(owner):
        tests.append(name + "_" + kind + "_tools")
        _tools_test(
            name = tests[-1],
            size = "small",
            kind = kind,
            only_classes = only_classes,
            only_families = only_families,
            target_under_test = ":" + owner + "." + kind,
        )
    return tests

def check_results_tests(name, families, owner = None, target = None):
    """Checks that each check target of the owner runs the tools of these families on the target and can run every tool of its sources, and returns the names of the tests."""
    owner = owner or name
    tests = []
    for kind, ran in families.items():
        tests.append(name + "_" + kind + "_results")
        _results_test(
            name = tests[-1],
            size = "small",
            checked = target or owner,
            families = ran,
            kind = kind,
            target_under_test = ":" + owner + "." + kind,
        )
    return tests
