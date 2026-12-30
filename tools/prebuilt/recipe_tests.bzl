"""Tests that a recipe's actions do not depend on the command line's target and host flags, that FAMILIES names prebuilt tools, that no recipe action takes the host's Xcode, that recipes share the tools they build, and that source mode builds a prebuilt tool from source."""

load("@bazel_lib//lib:run_binary.bzl", "run_binary")
load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//cli/prebuilt:tools.bzl", "ANY_HOST", "PREBUILT_TOOLS")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load(":recipe.bzl", "FAMILIES", "RecipeSourcesInfo", "recipe_keys", "recipe_name", "sources_aspect")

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
    "//command_line_option:host_macos_minimum_os": "99.0",
    "//command_line_option:instrument_test_targets": True,
    "//command_line_option:instrumentation_filter": "^//",
    str(Label("//cc/private/toolchain:macos_llvm")): False,
    str(Label("//config:cross_tests")): True,
    str(Label("//config:prebuilt")): False,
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

_XcodeActionsInfo = provider(
    doc = "Actions of a build closure whose environment names an Xcode.",
    fields = {"actions": "Depset of '<label>: <mnemonic>' strings."},
)

def _xcode_actions_aspect_impl(target, ctx):
    transitive = []
    for name in dir(ctx.rule.attr):
        value = getattr(ctx.rule.attr, name)
        for dep in value if type(value) == "list" else value.keys() if type(value) == "dict" else [value]:
            if type(dep) == "Target" and _XcodeActionsInfo in dep:
                transitive.append(dep[_XcodeActionsInfo].actions)
    direct = ["{}: {}".format(target.label, action.mnemonic) for action in target.actions if "XCODE_VERSION_OVERRIDE" in (action.env or {})]
    return [_XcodeActionsInfo(actions = depset(direct, transitive = transitive))]

_xcode_actions_aspect = aspect(
    implementation = _xcode_actions_aspect_impl,
    attr_aspects = ["*"],
)

def _xcode_actions_impl(ctx):
    return [_XcodeActionsInfo(actions = depset(transitive = [recipe[_XcodeActionsInfo].actions for recipe in ctx.attr.recipes]))]

_xcode_actions = rule(
    implementation = _xcode_actions_impl,
    attrs = {"recipes": attr.label_list(mandatory = True, aspects = [_xcode_actions_aspect])},
)

def _no_xcode(env, target):
    asserts.equals(env, [], target[_XcodeActionsInfo].actions.to_list(), "actions that take the Xcode of the host")

_no_xcode_test = target_test(_no_xcode)

def _closure_impl(ctx):
    return [ctx.attr.of[RecipeSourcesInfo]]

_closure = rule(
    implementation = _closure_impl,
    attrs = {"of": attr.label(mandatory = True, aspects = [sources_aspect])},
)

def _ready_made_program(env, target):
    asserts.equals(env, ["LICENSE"], [f.basename for f in target[RecipeSourcesInfo].files.to_list()])

_ready_made_program_test = target_test(_ready_made_program)

_BundleRootInfo = provider(
    doc = "Output root of the bundle tool of a recipe.",
    fields = {"root": "Path of the output root."},
)

def _bundle_root_aspect_impl(_target, ctx):
    if hasattr(ctx.rule.attr, "build"):
        return [ctx.rule.attr.build[_BundleRootInfo]]
    return [_BundleRootInfo(root = ctx.rule.attr._bundle[DefaultInfo].files_to_run.executable.root.path)]

_bundle_root_aspect = aspect(
    implementation = _bundle_root_aspect_impl,
    attr_aspects = ["build"],
)

_BundleRootsInfo = provider(
    doc = "Output root of the bundle tool of each recipe.",
    fields = {"roots": "List of the output roots, one per recipe."},
)

def _bundle_roots_impl(ctx):
    return [_BundleRootsInfo(roots = [recipe[_BundleRootInfo].root for recipe in ctx.attr.recipes])]

_bundle_roots = rule(
    implementation = _bundle_roots_impl,
    attrs = {"recipes": attr.label_list(mandatory = True, aspects = [_bundle_root_aspect])},
)

def _shared_tools(env, target):
    roots = target[_BundleRootsInfo].roots
    asserts.true(env, all(roots), "a bundle tool has no output root: " + repr(roots))
    asserts.equals(env, [roots[0]] * len(roots), roots, "recipes build their tools once each")

_shared_tools_test = target_test(_shared_tools)

def recipe_config_tests(name, tools, recipes, shared):
    """Declares, per recipe of tools, a test that it runs the same actions under a plain and a dirty command line, the FAMILIES test, and the test that no action of recipes takes the host's Xcode, which only a macOS host can show, the test that a program given as a file is not a source of the recipe, and the test that the shared recipes, which build on ANY_HOST, build their tools in one configuration."""
    tests = []
    for tool in tools:
        for key in recipe_keys(tool):
            recipe = recipe_name(tool, key)
            _recipe_configs(name = recipe + "_configs", recipe = ":" + recipe, tags = ["manual"], testonly = True)
            _same_actions_test(name = recipe + "_config_test", size = "small", target_under_test = ":" + recipe + "_configs")
            tests.append(":" + recipe + "_config_test")
    starlark_test(
        name = name + "_families",
        mode = "unit",
        checks = [expect_equal("families_are_prebuilt_tools", [tool for tool in FAMILIES if tool not in PREBUILT_TOOLS], [])],
    )
    _xcode_actions(name = name + "_xcode_actions", recipes = [recipes], tags = ["manual"], testonly = True)
    _no_xcode_test(
        name = name + "_no_xcode",
        size = "small",
        # Why: Xcode actions exist on macOS only.
        target_compatible_with = ["@platforms//os:macos"],
        target_under_test = ":" + name + "_xcode_actions",
    )
    run_binary(name = name + "_runs_a_file", srcs = ["//:LICENSE"], outs = [name + "_ran"], tool = "build.sh", tags = ["manual"], testonly = True)
    _closure(name = name + "_closure", of = ":" + name + "_runs_a_file", tags = ["manual"], testonly = True)
    _ready_made_program_test(name = name + "_ready_made_program", size = "small", target_under_test = ":" + name + "_closure")
    _bundle_roots(name = name + "_bundle_roots", recipes = shared, tags = ["manual"], testonly = True)
    _shared_tools_test(
        name = name + "_shared_tools",
        size = "small",
        # Why: the shared recipes build on ANY_HOST only.
        target_compatible_with = platform_constraints(ANY_HOST),
        target_under_test = ":" + name + "_bundle_roots",
    )
    native.test_suite(name = name, tests = tests + [":" + name + suffix for suffix in ["_families", "_no_xcode", "_ready_made_program", "_shared_tools"]])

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

def source_mode_tests(name, tools, **kwargs):
    """Declares, per entry of tools, a test that the tool label a rule uses resolves to its from-source build, the entry's value, on ANY_HOST in source mode. The kwargs go to each test."""
    tests = []
    for tool, source in sorted(tools.items()):
        test = tool.rpartition(":")[2] + "_source_mode_test"
        _source_mode_test(name = test, source = source, target_under_test = tool, **kwargs)
        tests.append(":" + test)
    native.test_suite(name = name, tests = tests)
