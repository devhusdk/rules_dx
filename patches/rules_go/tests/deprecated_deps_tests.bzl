"""Analysis test that no bzl_library below a target depends on a deprecated target."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

_DeprecatedDepsInfo = provider(
    doc = "The deprecated targets one target reaches through deps.",
    fields = {
        "deprecation": "Deprecation message of the target itself, or None.",
        "edges": "Depset of (label, deprecated dep label) pairs of the target and everything below it.",
    },
)

def _deprecated_deps_impl(target, ctx):
    deps = [dep for dep in getattr(ctx.rule.attr, "deps", []) if _DeprecatedDepsInfo in dep]
    return [_DeprecatedDepsInfo(
        deprecation = getattr(ctx.rule.attr, "deprecation", None),
        edges = depset(
            [(str(target.label), str(dep.label)) for dep in deps if dep[_DeprecatedDepsInfo].deprecation],
            transitive = [dep[_DeprecatedDepsInfo].edges for dep in deps],
        ),
    )]

_deprecated_deps_aspect = aspect(
    implementation = _deprecated_deps_impl,
    doc = "Walks deps and records every dependency on a deprecated target.",
    attr_aspects = ["deps"],
)

def _impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, [], analysistest.target_under_test(env)[_DeprecatedDepsInfo].edges.to_list())
    return analysistest.end(env)

no_deprecated_deps_test = analysistest.make(
    _impl,
    extra_target_under_test_aspects = [_deprecated_deps_aspect],
)
