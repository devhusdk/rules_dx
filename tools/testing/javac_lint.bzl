"""Analysis test of the lint flags one Java compile gets."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load(":analysis_actions.bzl", "single_action")

visibility(["//..."])

def _javac_lint_impl(env, _target):
    action = single_action(env, "Javac")
    if action:
        lint = [arg for arg in action.argv if arg.startswith("-Xlint:") and arg != "-Xlint:all"]
        asserts.equals(env, env.ctx.attr.lint, lint, "lint flags besides the -Xlint:all of our own packages")

javac_lint_test = target_test(
    _javac_lint_impl,
    attrs = {"lint": attr.string_list(mandatory = True, doc = "The -Xlint flags the compile must get.")},
)
