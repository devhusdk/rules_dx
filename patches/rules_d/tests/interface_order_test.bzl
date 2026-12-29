"""Analysis test that a D library is compiled from a module before its interface files."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "actions_test")

visibility("private")

def _module_first_impl(env, actions):
    compiles = [action for action in actions if action.mnemonic == "Dcompile"]
    asserts.equals(env, 1, len(compiles), "Dcompile actions")
    for action in compiles:
        sources = [arg.rpartition(".")[2] for arg in action.argv if not arg.startswith("-") and arg.endswith((".d", ".di"))]
        asserts.equals(env, ["d", "di"], sources, "source kinds in command line order")

module_first_test = actions_test(_module_first_impl)
