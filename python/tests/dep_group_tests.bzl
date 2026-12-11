"""Analysis test that a dep_group missing from a pypi hub fails loudly."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

_DEP_GROUP = str(Label("@rules_py//uv/private/constraints/dep_group:dep_group"))

def _unknown_group_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "dep_group \"no-such-group\" is not defined in the hub")
    asserts.expect_failure(env, "its dep_groups are: sdist-native")
    return analysistest.end(env)

_unknown_group_test = analysistest.make(
    _unknown_group_impl,
    config_settings = {_DEP_GROUP: "no-such-group"},
    expect_failure = True,
)

def dep_group_tests(name, target):
    """Asserts that selecting a dep_group the hub lacks fails analysis instead of skipping the target."""
    _unknown_group_test(
        name = name,
        size = "small",
        testonly = True,
        target_under_test = target,
    )
