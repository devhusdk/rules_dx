"""The analysis test that programs share one copy of each Composer package."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//php/private:providers.bzl", "PhpInfo")
load("//tools/testing:action_input.bzl", "LINUX_X86_64")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility(["//php/tests/fixtures/composer"])

def _holds(output, folder):
    return output == folder or output.startswith(folder + "/") or folder.startswith(output + "/")

def _shared_packages_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    other = {package.name: package.tree for package in ctx.attr.other[PhpInfo].packages.to_list()}
    links = {
        output.short_path: action.inputs.to_list()
        for action in actions_with_mnemonic(env, "Symlink")
        for output in action.outputs.to_list()
    }
    written = [f.short_path for action in actions_with_mnemonic(env, "PhpAutoload") for f in action.outputs.to_list()]
    root = [path.removesuffix("/composer.json") for path in written if path.endswith("/%s.php/composer.json" % target.label.name)][0]
    shared = [package for package in target[PhpInfo].packages.to_list() if package.name in other]
    asserts.true(env, shared != [], "the two programs have a package in common")
    for package in shared:
        folder = root + "/vendor/" + package.name
        asserts.equals(env, other[package.name], package.tree)
        asserts.equals(env, [], [path for path in written if _holds(path, folder)], "the autoload action writes no file of " + package.name)
        asserts.equals(env, [[package.tree]], [links[path] for path in links if _holds(path, folder)], "the vendor folder links the one copy of " + package.name)
    return analysistest.end(env)

_shared_packages_test = analysistest.make(_shared_packages_impl, attrs = {
    "other": attr.label(providers = [PhpInfo], doc = "Another program with some of the same packages."),
})

def php_shared_packages_test(name, **kwargs):
    """Checks that a program links the same package copies as another program and writes none of its own."""
    _shared_packages_test(
        name = name,
        target_compatible_with = LINUX_X86_64,
        **kwargs,
    )
