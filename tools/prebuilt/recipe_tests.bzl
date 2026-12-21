"""Tests that a recipe's actions do not depend on the command line's target and host flags, that FAMILIES names prebuilt tools, and that source mode builds a prebuilt tool from source.

The dirty command line sets what --config=ci-cov and a developer's own flags change, apart from a plain build's
values, including the settings every recipe fixes.
"""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/prebuilt:tools.bzl", "PREBUILT_TOOLS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load(":recipe.bzl", "ANY_HOST", "FAMILIES", "recipe_keys", "recipe_name")

visibility("private")

_DIRTY = {
    "//command_line_option:collect_code_coverage": True,
    "//command_line_option:compilation_mode": "dbg",
    "//command_line_option:copt": ["-DDX_RECIPE_LEAK"],
    "//command_line_option:features": ["dx_recipe_leak"],
    "//command_line_option:host_compilation_mode": "dbg",
    "//command_line_option:host_conlyopt": ["-DDX_RECIPE_LEAK"],
    "//command_line_option:host_copt": ["-DDX_RECIPE_LEAK"],
    "//command_line_option:host_cxxopt": ["-DDX_RECIPE_LEAK"],
    "//command_line_option:instrument_test_targets": True,
    "//command_line_option:instrumentation_filter": "^//",
    str(Label("//config:cross_tests")): True,
    str(Label("//config:prebuilt")): False,
    str(Label("//ruby/private/quality:rubocop")): str(Label("//ruby/private/quality:rubocop_unconfigured")),
}

_split = transition(
    implementation = lambda settings, _attr: {"dirty": _DIRTY, "plain": settings},
    inputs = _DIRTY.keys(),
    outputs = _DIRTY.keys(),
)

_ActionKeysInfo = provider(
    doc = "Per action of a build closure, its first output path and a hash of what runs.",
    fields = {"keys": "Depset of '<first output path> <hash>' strings."},
)

def _action_key(action):
    outputs = [f.path for f in action.outputs.to_list()]
    what = [action.mnemonic, outputs, action.argv, action.env, action.content, action.substitutions]
    return "{} {}".format(outputs[0] if outputs else action.mnemonic, hash(repr(what)))

def _action_keys_aspect_impl(target, ctx):
    transitive = []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else value.keys() if type(value) == "dict" else [value]:
            if type(dep) == "Target" and _ActionKeysInfo in dep:
                transitive.append(dep[_ActionKeysInfo].keys)
    return [_ActionKeysInfo(keys = depset([_action_key(action) for action in target.actions], transitive = transitive))]

_action_keys_aspect = aspect(
    implementation = _action_keys_aspect_impl,
    attr_aspects = ["*"],
)

_RecipeConfigsInfo = provider(
    doc = "Action keys of one recipe built under a plain and a dirty command line.",
    fields = {"dirty": "Sorted action keys under _DIRTY.", "plain": "Sorted action keys under the command line."},
)

def _recipe_configs_impl(ctx):
    keys = {branch: sorted(target[_ActionKeysInfo].keys.to_list()) for branch, target in ctx.split_attr.recipe.items()}
    return [_RecipeConfigsInfo(dirty = keys["dirty"], plain = keys["plain"])]

_recipe_configs = rule(
    implementation = _recipe_configs_impl,
    attrs = {"recipe": attr.label(mandatory = True, cfg = _split, aspects = [_action_keys_aspect])},
)

def _same_actions(env, target):
    info = target[_RecipeConfigsInfo]
    plain = {key: None for key in info.plain}
    dirty = {key: None for key in info.dirty}
    asserts.true(env, len(info.plain) > 0, "the recipe has no actions")
    asserts.equals(env, [], [key for key in info.dirty if key not in plain], "actions only a dirty command line runs")
    asserts.equals(env, [], [key for key in info.plain if key not in dirty], "actions only a plain command line runs")

_same_actions_test = target_test(_same_actions)

def recipe_config_tests(name, tools):
    """Declares, per recipe of tools, a test that it runs the same actions under a plain and a dirty command line, and the FAMILIES test.

    Args:
        name: Name of the test suite.
        tools: Prebuilt tools whose recipes the test builds.
    """
    tests = []
    for tool in tools:
        for key in recipe_keys(tool):
            recipe = recipe_name(tool, key)
            _recipe_configs(name = recipe + "_configs", recipe = ":" + recipe, tags = ["manual"], testonly = True)
            _same_actions_test(name = recipe + "_config_test", target_under_test = ":" + recipe + "_configs")
            tests.append(":" + recipe + "_config_test")
    starlark_test(
        name = name + "_families",
        mode = "unit",
        checks = [expect_equal("families_are_prebuilt_tools", [tool for tool in FAMILIES if tool not in PREBUILT_TOOLS], [])],
    )
    native.test_suite(name = name, tests = tests + [":" + name + "_families"])

def _source_mode_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, Label(ctx.attr.source), analysistest.target_under_test(env).label, "the target --@rules_dx//config:prebuilt=false resolves to")
    return analysistest.end(env)

_source_mode_test = analysistest.make(
    _source_mode_impl,
    attrs = {"source": attr.string(mandatory = True, doc = "Label of the from-source build the tool label must resolve to.")},
    config_settings = {
        "//command_line_option:platforms": str(Label("//tools/platforms:" + ANY_HOST)),
        str(Label("//config:prebuilt")): False,
    },
)

def source_mode_tests(name, tools):
    """Declares, per entry of tools, a test that the tool label a rule uses resolves to its from-source build on ANY_HOST in source mode.

    Args:
        name: Name of the test suite.
        tools: Maps the tool label a rule uses, which goes through @dx_prebuilt, to the label of its from-source build.
    """
    tests = []
    for tool, source in sorted(tools.items()):
        test = tool.rpartition(":")[2] + "_source_mode_test"
        _source_mode_test(name = test, source = source, target_under_test = tool)
        tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
