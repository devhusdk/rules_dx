"""Analysis tests for the rules_py dep_group flags."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts", "unittest")
load("@rules_py//uv/private/extension:dep_groups.bzl", "resolve_dependency_group_specs")

visibility(["//gazelle/protobuf/tests/grpc", "//python/tests/fixtures/split_groups/..."])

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

def _install_dirs_impl(ctx):
    env = analysistest.begin(ctx)
    paths = [f.path for f in analysistest.target_under_test(env)[DefaultInfo].files.to_list()]
    for package in ctx.attr.packages:
        asserts.true(env, any(["__%s__" % package in path for path in paths]), "no install tree of %s in %s" % (package, paths))
    return analysistest.end(env)

_install_dirs_test = analysistest.make(
    _install_dirs_impl,
    attrs = {"packages": attr.string_list(mandatory = True)},
)

def hub_install_dirs_test(name, hub, packages):
    """Asserts that the hub gives the install trees of packages, which different dep_groups have, with no dep_group selected."""
    _install_dirs_test(
        name = name,
        size = "small",
        testonly = True,
        packages = packages,
        target_under_test = hub + "//:install_dirs",
    )

_CheckedFilesInfo = provider("The files of the target that a check looks at.", fields = ["files"])

def _checked_files_impl(_target, ctx):
    return [_CheckedFilesInfo(files = ctx.rule.attr._target[0][DefaultInfo].default_runfiles.files)]

_checked_files = aspect(implementation = _checked_files_impl)

def _checked_release_impl(ctx):
    env = analysistest.begin(ctx)
    paths = [f.path for f in analysistest.target_under_test(env)[_CheckedFilesInfo].files.to_list()]
    for release, seen in {ctx.attr.release: True, ctx.attr.other_release: False}.items():
        asserts.equals(env, seen, any([release in path for path in paths]), "%s in %s" % (release, paths))
    return analysistest.end(env)

_checked_release_test = analysistest.make(
    _checked_release_impl,
    attrs = {
        "other_release": attr.string(mandatory = True),
        "release": attr.string(mandatory = True),
    },
    extra_target_under_test_aspects = [_checked_files],
)

def checked_release_test(name, check, release, other_release):
    """Asserts that a check of a library sees one release of a package, not the one of another dep_group."""
    _checked_release_test(
        name = name,
        size = "small",
        testonly = True,
        other_release = other_release,
        release = release,
        target_under_test = check,
    )

def _repeated_include_impl(ctx):
    env = unittest.begin(ctx)
    groups = {
        "dev": [{"include-group": "tests"}, {"include-group": "ty"}],
        "tests": ["pytest"],
        "ty": ["ty", {"include-group": "tests"}],
    }
    asserts.equals(env, ["pytest", "ty", "pytest"], resolve_dependency_group_specs(groups, "dev"))
    return unittest.end(env)

_repeated_include_test = unittest.make(_repeated_include_impl)

def repeated_include_test(name):
    """Asserts that a dependency group which include-group reaches twice is expanded each time."""
    _repeated_include_test(name = name, size = "small")
