"""Tests that every quality tool writes the same capture each time it runs."""

load("//config:tool_defaults.bzl", "TOOL_DEFAULTS")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:rlocation.bzl", "runfiles_path")
load("//core/quality:quality_tool.bzl", "DxQualityToolInfo", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "single_target")
load("//core/testing:config_subject.bzl", "config_attr", "config_transition")
load("//rust:defs.bzl", "rust_test")
load("//tools/testing:action_replay.bzl", "AspectReplayInfo", "ReplayInfo", "replay_aspect_requiring", "replay_record", "replay_tool")
load("//tools/testing:rebuilt_identical.bzl", "replayed_identical_test")
load(":all_languages.bzl", "real_asciidoctor_lint_aspect", "real_captured_tools", "real_rust_typecheck_aspect")
load(":real_aspect_subject.bzl", "REAL_ASPECTS")
load(":runner_matrix_tests.bzl", "PLATFORM_FLAGS", "compatible")

visibility("private")

_STAMPED_TOOL_CONFIG = "shellcheck_path_collision"

_ToolsInfo = provider(
    doc = "Tools the quality actions of a target may run.",
    fields = {"tools": "List of executable targets."},
)

def _tools_aspect_impl(_target, ctx):
    upstream = single_target(getattr(ctx.rule.attr, "upstream", None))
    tools = (upstream[_ToolsInfo].tools if upstream and _ToolsInfo in upstream else []) + [ctx.attr._dart_summary_analyzer] + [helper_target(dep) for dep in [ctx.attr._jvm_host, ctx.attr._quality_exec, ctx.attr._quality_plan]]
    for name in TOOL_DEFAULTS:
        flag = getattr(ctx.attr, "_" + name)
        tools.append(flag[DxQualityToolInfo].binary if DxQualityToolInfo in flag else flag)
    return [_ToolsInfo(tools = [tool for tool in tools if tool[DefaultInfo].files_to_run and tool[DefaultInfo].files_to_run.executable])]

_tools_aspect = aspect(
    implementation = _tools_aspect_impl,
    doc = "Finds the tools of the quality actions, whose runfiles trees a replay stages.",
    attr_aspects = ["upstream"],
    attrs = {
        "_dart_summary_analyzer": attr.label(cfg = "exec", default = "@dart_analyzer_source//:summary_analyzer", executable = True),
        "_jvm_host": helper_attr("jvm_host"),
        "_quality_exec": helper_attr("quality_exec"),
        "_quality_plan": helper_attr("quality_plan"),
    } | {"_" + name: attr.label(default = "//config:" + name) for name in TOOL_DEFAULTS},
)

_replay_aspect = replay_aspect_requiring(real_asciidoctor_lint_aspect, real_rust_typecheck_aspect, attr_aspects = [], *REAL_ASPECTS)

def _captures_impl(ctx):
    target = ctx.attr.target[0]
    replay = target[AspectReplayInfo].replay
    actions = [action for action in replay.actions.to_list() if action.mnemonic.startswith("DxRealQuality")]
    if not actions:
        fail("no tool runs on %s" % target.label)
    trees = {tree: True for action in actions for tree in replay_record(ctx, action)["runfiles_trees"]}
    tools = {}
    for tool in target[_ToolsInfo].tools:
        name = runfiles_path(ctx.workspace_name, tool[DefaultInfo].files_to_run.executable.short_path)
        if name in trees:
            tools[name] = tool
    results = [f for action in replay.actions.to_list() if action.mnemonic == "DxQualityParse" for f in action.outputs]
    return [DefaultInfo(files = depset(results)), AspectReplayInfo(replay = ReplayInfo(
        actions = depset(actions),
        direct = depset(),
        tool_runfiles = replay.tool_runfiles.merge_all([tool[DefaultInfo].default_runfiles for tool in tools.values()]),
        tools = depset([replay_tool(ctx, tool) for tool in tools.values()], transitive = [replay.tools]),
    ))]

_captures = rule(
    implementation = _captures_impl,
    cfg = no_coverage_transition,
    doc = "Carries the actions that run the quality tools on target under one TEST_CONFIGS entry.",
    attrs = {
        "config": config_attr(),
        "target": attr.label(
            doc = "Target the tools check.",
            aspects = [_tools_aspect, _replay_aspect],
            cfg = config_transition,
            mandatory = True,
        ),
    },
)

def _checked_here(case):
    """Returns whether case checks code of the host with a tool that Bazel can share between builds."""
    return "target_compatible_with" not in case and case["config"] != _STAMPED_TOOL_CONFIG

def steady_capture_tests(name, cases):
    """Declares a test per target and configuration in cases that runs the tools again on it, on each platform where one of its cases runs, a test that every tool with a capture finds something in one of the targets, and a test_suite named name over them."""
    captured = real_captured_tools()
    platforms = {}
    for case in [case for case in cases if _checked_here(case) and case["tool"] in captured]:
        found = platforms.setdefault((native.package_relative_label(case["target"]), case["config"]), {})
        for platform in PLATFORM_FLAGS:
            found[platform] = found.get(platform, False) or case.get(platform, False)
    subjects = []
    tests = ["%s_find_something_test" % name]
    for (target, config), flags in platforms.items():
        subjects.append("_".join([name, target.package.removeprefix("core/quality/testdata").removeprefix("/"), target.name, config]).replace("/", "_"))
        _captures(name = subjects[-1], testonly = True, config = config, tags = ["manual"], target = target)
        tests.append(subjects[-1] + "_test")
        replayed_identical_test(
            name = tests[-1],
            size = "small",
            target_compatible_with = compatible(flags),
            targets = [":" + subjects[-1]],
        )
    rust_test(
        name = tests[0],
        size = "small",
        srcs = ["steady_captures_test.rs"],
        data = [":" + subject for subject in subjects],
        env = {
            "CAPTURED_TOOLS": " ".join(captured),
            "RESULTS": " ".join(["$(rootpaths :%s)" % subject for subject in subjects]),
        },
        target_compatible_with = compatible({}),
        deps = [
            "//core/quality/result:quality_result",
            "//tools/testing:dx_testing",
        ],
    )
    native.test_suite(name = name, tests = [":" + test for test in tests])
