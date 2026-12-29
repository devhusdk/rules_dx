"""Checks that a replay maps output paths only where Bazel does."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing:analysis_actions.bzl", "sole_file_write")

visibility("private")

def _impl(ctx):
    env = analysistest.begin(ctx)
    replayed = json.decode(sole_file_write(env))["actions"]
    asserts.equals(env, ctx.attr.mapped, any([action["maps_paths"] for action in replayed]))
    return analysistest.end(env)

def _replay_mode_test(mode):
    return analysistest.make(
        _impl,
        attrs = {"mapped": attr.bool(mandatory = True, doc = "Whether the replay may map paths.")},
        config_settings = {"//command_line_option:experimental_output_paths": mode},
    )

mapped_replay_test = _replay_mode_test("strip")

unmapped_replay_test = _replay_mode_test("off")
