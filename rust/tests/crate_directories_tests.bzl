"""Analysis test that a third-party crate names its directories, not each file in them."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    crate_info = analysistest.target_under_test(env)[rust_common.crate_info]
    root = "src/lib.rs"
    crate = crate_info.root.path.removesuffix(root)
    actions = actions_with_mnemonic(env, "Rustc")
    asserts.equals(env, 1, len(actions), "want one Rustc action")
    for action in actions:
        inputs = [f.path.removeprefix(crate) for f in action.inputs.to_list() if f.path.startswith(crate)]
        for path in [root, "tests"]:
            asserts.true(env, path in inputs, "Rustc does not read {}".format(path))
        nested = [path for path in inputs for parent in inputs if path.startswith(parent + "/")]
        asserts.equals(env, [], nested, "files that a directory input already holds")
    return analysistest.end(env)

_crate_directories_test = analysistest.make(_impl)

def crate_directories_test(name, size, target_under_test, **kwargs):
    """Fails when a crate with its root in `src/` and a `tests/` directory has inputs for single files in `tests/`."""
    _crate_directories_test(name = name, target_under_test = target_under_test, size = size, **kwargs)
