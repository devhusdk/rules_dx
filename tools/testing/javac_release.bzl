"""Analysis test of the --release flag one Java compile gets at language level 17."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")
load(":analysis_actions.bzl", "single_action")

visibility(["//..."])

def _javac_release_impl(env, _target):
    action = single_action(env, "Javac")
    if action:
        argv = action.argv
        release = [argv[i + 1] for i in range(len(argv) - 1) if argv[i] == "--release"]
        asserts.equals(env, env.ctx.attr.release, release, "a level 17 compile without --release accepts newer APIs")

javac_release_test = target_test(
    _javac_release_impl,
    attrs = {"release": attr.string_list(doc = "The --release values the compile must get.")},
    config_settings = {"//command_line_option:java_language_version": "17"},
)
