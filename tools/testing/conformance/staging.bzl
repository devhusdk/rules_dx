"""Shared analysis tests that include staging hides undeclared schemas and roots every staged input."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

def undeclared_input_test(mnemonic, extension, noun = "include"):
    """Returns an analysistest rule asserting the mnemonic action sees the declared lost schema and not the undeclared hidden one; noun names the dependency kind in failures."""
    lost = "lost." + extension
    hidden = "hidden." + extension

    def _impl(ctx):
        env = analysistest.begin(ctx)
        action = actions_with_mnemonic(env, mnemonic)[0]
        names = [f.basename for f in action.inputs.to_list()]
        asserts.true(env, lost in names, "declared schema missing: " + str(names))
        asserts.false(env, hidden in names, "undeclared " + noun + " is readable: " + str(names))
        return analysistest.end(env)

    return analysistest.make(_impl)

def stage_info_test(info, root_suffix, staged_marker):
    """Returns an analysistest rule asserting every stage root of info ends in root_suffix and every staged file path contains staged_marker."""

    def _impl(ctx):
        env = analysistest.begin(ctx)
        stage = analysistest.target_under_test(env)[info]
        roots = stage.stage_roots.to_list()
        asserts.true(env, len(roots) > 0, "no include roots")
        for root in roots:
            asserts.true(env, root.endswith(root_suffix), "include root: " + root)
        for f in stage.staged.to_list():
            asserts.true(env, staged_marker in f.path, "unstaged input " + f.path)
        return analysistest.end(env)

    return analysistest.make(_impl)
