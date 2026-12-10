"""Analysis tests for upstream-forwarding quality aspects on a target whose transitioned upstream is unset."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform.bzl", "platform_transition")
load("//go/private:go_analysis.bzl", "GoAnalysisInfo", "go_analysis_aspect")
load("//typescript/private/quality:tsc.bzl", "TscInfo", "tsc_aspect")
load(":compile_check.bzl", "CompileCheckInfo", "compile_check_aspect")

visibility(["//core/quality/tests"])

def _unset_upstream_fixture_impl(_ctx):
    return [DefaultInfo()]

unset_upstream_fixture = rule(
    implementation = _unset_upstream_fixture_impl,
    doc = "Optional upstream behind a platform transition, left unset.",
    attrs = {
        "platform": attr.label(doc = "Platform the upstream would build for."),
        "upstream": attr.label(doc = "Left unset by the fixture.", cfg = platform_transition),
    },
)

def _unset_upstream_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    for name, provider in [("GoAnalysisInfo", GoAnalysisInfo), ("TscInfo", TscInfo), ("CompileCheckInfo", CompileCheckInfo)]:
        asserts.false(env, provider in target, "an unset upstream forwards no " + name)
    return analysistest.end(env)

_unset_upstream_test = analysistest.make(
    _unset_upstream_impl,
    extra_target_under_test_aspects = [compile_check_aspect, go_analysis_aspect, tsc_aspect],
)

def unset_upstream_analysis_tests(name, size):
    """Instantiates the unset transitioned upstream test."""
    unset_upstream_fixture(
        name = name + "_fixture",
        platform = "//tools/platforms:linux_x86_64",
        tags = ["manual"],
    )
    _unset_upstream_test(
        name = name,
        size = size,
        target_under_test = ":" + name + "_fixture",
    )
