"""Shared analysis test that include staging hides undeclared schemas."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility(["//capnproto/tests", "//flatbuffers/tests", "//thrift/tests"])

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
