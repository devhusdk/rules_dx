"""Analysis test for the go command that dx runs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

def _not_built_impl(ctx):
    env = analysistest.begin(ctx)
    built = [action.mnemonic for action in analysistest.target_actions(env) if action.mnemonic.startswith("Go")]
    asserts.equals(env, [], built)
    return analysistest.end(env)

go_command_not_built_test = analysistest.make(
    _not_built_impl,
    doc = "Asserts that no Go action builds the target.",
)
