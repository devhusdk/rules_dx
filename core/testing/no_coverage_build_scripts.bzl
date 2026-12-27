"""Fails when a target built with coverage on configures a cargo_build_script with coverage on."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load(":defs.bzl", "coverage_subject_settings", "target_test")
load(":reached.bzl", "rule_deps")

visibility(["//core/...", "//d/...", "//rego/...", "//swift/...", "//tools/..."])

_CoveredBuildScriptsInfo = provider(doc = "cargo_build_script targets configured with coverage on.", fields = ["labels"])

def _covered_build_scripts_aspect_impl(target, ctx):
    transitive = []
    for dep in rule_deps(ctx):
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
    config_settings = coverage_subject_settings(),
    extra_target_under_test_aspects = [_covered_build_scripts_aspect],
)

def no_coverage_build_scripts_test(name, target_under_test, size, **kwargs):
    """Fails when target_under_test, built with coverage on, configures a cargo_build_script with coverage on."""
    _build_scripts_test(name = name, target_under_test = target_under_test, size = size, **kwargs)
