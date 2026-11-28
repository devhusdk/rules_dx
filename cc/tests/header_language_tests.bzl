"""Analysis tests for where the C/C++ header language aspect runs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("//cc/private:clang_syntax.bzl", "CcHeaderLanguageInfo", "cc_header_language_aspect")

_ReachedDepsInfo = provider(
    doc = "Whether the header language aspect ran on each direct dep.",
    fields = {"reached": "dict of string to bool: dep label to whether it carries CcHeaderLanguageInfo."},
)

def _reached_deps_impl(_target, ctx):
    """Records which direct deps the header language aspect ran on."""
    return [_ReachedDepsInfo(reached = {str(dep.label): CcHeaderLanguageInfo in dep for dep in ctx.rule.attr.deps})]

_reached_deps_aspect = aspect(
    implementation = _reached_deps_impl,
    doc = "Reads the header language result of each direct dep.",
    requires = [cc_header_language_aspect],
)

def _skips_external_impl(ctx):
    """Checks that the aspect reached the main-repo dep and skipped the external one."""
    env = analysistest.begin(ctx)
    reached = analysistest.target_under_test(env)[_ReachedDepsInfo].reached
    local = [label for label in reached if label.startswith("@@//")]
    external = [label for label in reached if not label.startswith("@@//")]
    asserts.equals(env, 1, len(local), "want one main-repo dep, got %s" % reached)
    asserts.equals(env, 1, len(external), "want one external dep, got %s" % reached)
    asserts.equals(env, [True], [reached[label] for label in local], "the aspect runs on the main-repo dep")
    asserts.equals(env, [False], [reached[label] for label in external], "the aspect does not run on the external dep")
    return analysistest.end(env)

_skips_external_test = analysistest.make(
    _skips_external_impl,
    extra_target_under_test_aspects = [_reached_deps_aspect],
)

def header_language_analysis_tests(name, **kwargs):
    """Instantiates the header language aspect analysis tests."""
    cc_library(
        name = name + "_local_dep",
        testonly = True,
        tags = ["manual"],
    )
    cc_library(
        name = name + "_subject",
        testonly = True,
        tags = ["manual"],
        deps = [
            ":" + name + "_local_dep",
            "@googletest//:gtest",
        ],
    )
    _skips_external_test(
        name = name,
        target_under_test = ":" + name + "_subject",
        **kwargs
    )
