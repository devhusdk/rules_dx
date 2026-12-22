"""Analysis tests for the sources a PHP autoloader is built from."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing:action_input.bzl", "LINUX_X86_64", "action_input_test")
load("//tools/testing:analysis_actions.bzl", "single_action")

visibility("private")

def php_autoload_input_test(name, target, file, present):
    """Checks whether the autoload action of target reads file."""
    action_input_test(name, target, "PhpAutoload", file, present)

def _runs(argv, flag, count):
    return [argv[i + 1:i + 1 + count] for i in range(len(argv) - count) if argv[i] == flag]

def _autoload_package_impl(ctx):
    env = analysistest.begin(ctx)
    action = single_action(env, "PhpAutoload")
    if action:
        roots = [run[1] for run in _runs(action.argv, "--package", 2)]
        files = [run[0] for run in _runs(action.argv, "--package-file", 1)]
        asserts.equals(env, [ctx.attr.root], roots, "package roots in " + str(action.argv))
        asserts.true(env, ctx.attr.file in files, "--package-file " + ctx.attr.file + " missing from " + str(action.argv))
    return analysistest.end(env)

_autoload_package_test = analysistest.make(_autoload_package_impl, attrs = {
    "file": attr.string(doc = "Exec path of a package file the autoload action stages."),
    "root": attr.string(doc = "Exec path of the one package root."),
})

def php_autoload_package_test(name, target, root, file):
    """Checks that the autoload action of target names one package root and stages file from the declared package files."""
    _autoload_package_test(
        name = name,
        size = "small",
        target_under_test = target,
        root = root,
        file = file,
        target_compatible_with = LINUX_X86_64,
    )
