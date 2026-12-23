"""Analysis test that a third-party crate names its directories, not each file in them."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

_ROOT = "src/lib.rs"

def _impl(ctx):
    env = analysistest.begin(ctx)
    crate_info = analysistest.target_under_test(env)[rust_common.crate_info]
    crate = crate_info.root.path.removesuffix(_ROOT)
    actions = actions_with_mnemonic(env, "Rustc")
    asserts.equals(env, 1, len(actions), "want one Rustc action")
    for action in actions:
        inputs = [f.path.removeprefix(crate) for f in action.inputs.to_list() if f.path.startswith(crate)]
        for path in [_ROOT, ctx.attr.input]:
            asserts.true(env, path in inputs, "Rustc does not read {}".format(path))
        nested = [path for path in inputs for parent in inputs if path.startswith(parent + "/")]
        asserts.equals(env, [], nested, "files that a directory input already holds")
    return analysistest.end(env)

_crate_directories_test = analysistest.make(_impl, attrs = {"input": attr.string(mandatory = True)})

def crate_directories_test(name, size, target_under_test, input, **kwargs):
    """Fails when a crate with its root in `src/` does not take `input`, a file or directory, as one Rustc input."""
    _crate_directories_test(name = name, target_under_test = target_under_test, input = input, size = size, **kwargs)
