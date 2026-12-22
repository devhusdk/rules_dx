"""Proves a target-carried tool finds its runfiles beside itself, as dart finds its snapshots."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:test_configs.bzl", "TEST_CONFIGS")
load(":all_languages.bzl", "real_dart_format_aspect")

visibility("private")

def _target_tool_runfiles_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [action for action in analysistest.target_under_test(env).actions if action.mnemonic.startswith("DxRealQuality")]
    asserts.true(env, len(actions) > 0, "no action runs dart")
    for action in actions:
        inputs = action.inputs.to_list()
        dart = [f for f in inputs if f.basename in ["dart", "dart.exe"] and f.dirname.endswith("/sdk/bin")]
        asserts.equals(env, 1, len(dart), "the action stages one dart binary: %s" % [f.path for f in dart])
        snapshots = [f for f in inputs if dart and f.dirname == dart[0].dirname + "/snapshots"]
        asserts.true(env, len(snapshots) > 0, "the snapshots dart reads beside itself are not inputs at their exec paths")
    return analysistest.end(env)

target_tool_runfiles_test = analysistest.make(
    _target_tool_runfiles_impl,
    extra_target_under_test_aspects = [real_dart_format_aspect],
    config_settings = {str(Label(flag)): value for flag, value in TEST_CONFIGS["default"].items()},
)
