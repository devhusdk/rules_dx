"""Analysis tests for the rules_py dep_group flags."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility(["//gazelle/protobuf/tests/grpc"])

_DEP_GROUP = str(Label("@rules_py//uv/private/constraints/dep_group:dep_group"))
_BASELINE = str(Label("@rules_py//uv/private/constraints/dep_group:baseline"))

def _unknown_group_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "dep_group \"no-such-group\" is not defined by any hub")
    asserts.expect_failure(env, "defines: sdist-native;")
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

def _root(target, basename):
    info = target[DefaultInfo]
    files = info.files.to_list() + info.default_runfiles.files.to_list()
    return depset([f.root.path for f in files if f.basename == basename]).to_list()

def _reset_impl(ctx):
    env = analysistest.begin(ctx)
    got = _root(analysistest.target_under_test(env), ctx.attr.file)
    want = _root(ctx.attr.reference, ctx.attr.file)
    asserts.true(env, len(want) == 1, "%s has no single %s" % (ctx.attr.reference.label, ctx.attr.file))
    asserts.equals(env, want, got, "the target forks the configuration of a dep_group consumer")
    return analysistest.end(env)

_reset_test = analysistest.make(
    _reset_impl,
    attrs = {
        "file": attr.string(mandatory = True),
        "reference": attr.label(mandatory = True),
    },
    config_settings = {_DEP_GROUP: "grpc-tests", _BASELINE: ""},
)

def dep_group_reset_test(name, target, file):
    """Asserts the generated file of target, or of its runfiles, builds in the same configuration under a Python consumer's dep_group as without it."""
    _reset_test(
        name = name,
        size = "small",
        testonly = True,
        file = file,
        reference = target,
        target_under_test = target,
    )
