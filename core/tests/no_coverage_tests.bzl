"""Analysis tests that no_coverage_transition turns coverage off on its edge."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core/testing:defs.bzl", "target_test")

visibility(["//core/...", "//d/...", "//fortran/...", "//rego/...", "//rust/...", "//swift/...", "//tools/...", "//zig/..."])

_CoverageSeenInfo = provider(doc = "Coverage state a target was built with.", fields = ["enabled", "defaults"])

def _reader_impl(ctx):
    return [_CoverageSeenInfo(enabled = ctx.configuration.coverage_enabled, defaults = ctx.attr.coverage_defaults)]

_reader = rule(
    implementation = _reader_impl,
    attrs = {"coverage_defaults": attr.bool()},
)

def _probe_impl(ctx):
    return [
        ctx.attr.dep[0][_CoverageSeenInfo],
        DefaultInfo(),
    ]

_probe = rule(
    implementation = _probe_impl,
    attrs = {"dep": attr.label(cfg = no_coverage_transition)},
)

def _off_impl(env, target):
    asserts.false(env, target[_CoverageSeenInfo].enabled, "dependency built with coverage on")

_off_test = target_test(
    _off_impl,
    config_settings = {"//command_line_option:collect_code_coverage": True},
)

def _defaults_impl(env, target):
    asserts.true(env, target[_CoverageSeenInfo].defaults, "dependency kept a coverage-only option")

_defaults_test = target_test(
    _defaults_impl,
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrument_test_targets": True,
        "//command_line_option:instrumentation_filter": "^//",
    },
)

_LauncherEdgeInfo = provider(doc = "Whether the native launcher attr went through a transition.", fields = ["transitioned"])

def _launcher_probe_impl(ctx):
    return [_LauncherEdgeInfo(transitioned = type(ctx.attr._exec_launcher) == "list")]

_launcher_probe = rule(
    implementation = _launcher_probe_impl,
    attrs = NATIVE_LAUNCHER_ATTRS,
)

def _launcher_impl(env, target):
    asserts.true(env, target[_LauncherEdgeInfo].transitioned, "native launcher attr has no transition")

_launcher_test = target_test(
    _launcher_impl,
    config_settings = {"//command_line_option:collect_code_coverage": True},
)

_CoveredBuildScriptsInfo = provider(doc = "cargo_build_script targets configured with coverage on.", fields = ["labels"])

def _dep_targets(value):
    if type(value) == "Target":
        return [value]
    if type(value) == "list":
        return [item for item in value if type(item) == "Target"]
    if type(value) == "dict":
        return [item for item in list(value.keys()) + list(value.values()) if type(item) == "Target"]
    return []

def _covered_build_scripts_aspect_impl(target, ctx):
    transitive = []
    for name in dir(ctx.rule.attr):
        for dep in _dep_targets(getattr(ctx.rule.attr, name)):
            if _CoveredBuildScriptsInfo in dep:
                transitive.append(dep[_CoveredBuildScriptsInfo].labels)
    direct = [str(target.label)] if ctx.rule.kind == "cargo_build_script" and ctx.configuration.coverage_enabled else []
    return [_CoveredBuildScriptsInfo(labels = depset(direct, transitive = transitive))]

_covered_build_scripts_aspect = aspect(
    implementation = _covered_build_scripts_aspect_impl,
    attr_aspects = ["*"],
)

def _build_scripts_impl(env, target):
    asserts.equals(env, [], target[_CoveredBuildScriptsInfo].labels.to_list(), "cargo_build_script configured with coverage on")

_build_scripts_test = target_test(
    _build_scripts_impl,
    config_settings = {"//command_line_option:collect_code_coverage": True},
    extra_target_under_test_aspects = [_covered_build_scripts_aspect],
)

def no_coverage_build_scripts_test(name, target_under_test, size, **kwargs):
    """Fails when target_under_test, built with coverage on, configures a cargo_build_script with coverage on."""
    _build_scripts_test(name = name, target_under_test = target_under_test, size = size, **kwargs)

_CoverageOptionsKeptInfo = provider(doc = "Target configurations that turned coverage off but kept a coverage-only option.", fields = ["labels"])

def _coverage_options_kept_aspect_impl(target, ctx):
    transitive = []
    for name in dir(ctx.rule.attr):
        for dep in _dep_targets(getattr(ctx.rule.attr, name)):
            if _CoverageOptionsKeptInfo in dep:
                transitive.append(dep[_CoverageOptionsKeptInfo].labels)
    root = ctx.bin_dir.path
    seen = ctx.attr._seen[_CoverageSeenInfo]
    kept = not seen.enabled and not seen.defaults and "-exec" not in root and "noconfig" not in root
    return [_CoverageOptionsKeptInfo(labels = depset(["{} in {}".format(target.label, root)] if kept else [], transitive = transitive))]

_coverage_options_kept_aspect = aspect(
    implementation = _coverage_options_kept_aspect_impl,
    attr_aspects = ["*"],
    attrs = {"_seen": attr.label(default = "//core/tests:no_coverage_reader")},
)

def _coverage_options_impl(env, target):
    asserts.equals(env, [], target[_CoverageOptionsKeptInfo].labels.to_list(), "coverage turned off without resetting the coverage-only options")

_coverage_options_test = target_test(
    _coverage_options_impl,
    config_settings = {
        "//command_line_option:collect_code_coverage": True,
        "//command_line_option:instrument_test_targets": True,
        "//command_line_option:instrumentation_filter": "^//",
    },
    extra_target_under_test_aspects = [_coverage_options_kept_aspect],
)

def no_coverage_options_test(name, target_under_test, size, **kwargs):
    """Fails when target_under_test, built with coverage on, turns coverage off for a target dependency but keeps a coverage-only option, splitting the uninstrumented configuration."""
    _coverage_options_test(name = name, target_under_test = target_under_test, size = size, **kwargs)

def no_coverage_tests(name):
    """Declares the coverage-off probes and the test that reads them, all prefixed with name."""
    native.config_setting(
        name = name + "_coverage_defaults",
        values = {
            "instrument_test_targets": "false",
            "instrumentation_filter": "-/javatests[/:],-/test/java[/:]",
        },
    )
    _reader(
        name = name + "_reader",
        coverage_defaults = select({
            ":" + name + "_coverage_defaults": True,
            "//conditions:default": False,
        }),
    )
    _probe(name = name + "_probe", dep = ":" + name + "_reader")
    _off_test(name = name + "_edge", size = "small", target_under_test = ":" + name + "_probe")
    _defaults_test(name = name + "_defaults", size = "small", target_under_test = ":" + name + "_probe")
    _launcher_probe(name = name + "_launcher_probe")
    _launcher_test(name = name + "_launcher", size = "small", target_under_test = ":" + name + "_launcher_probe")
    native.test_suite(name = name, tests = [":" + name + "_edge", ":" + name + "_defaults", ":" + name + "_launcher"])
