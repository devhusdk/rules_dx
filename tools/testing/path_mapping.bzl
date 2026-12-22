"""An analysis test that actions name no output path of their own configuration, so configurations share them."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load(":analysis_actions.bzl", "actions_with_mnemonic")

visibility(["//apple/tests", "//elixir/tests/conformance", "//erlang/tests/conformance", "//ocaml/tests/fixtures/negative", "//ruby/tests", "//rust/tests/fixtures/wasm_bindgen"])

_OUTPUT_ROOT = "bazel-out/"

_MAPPED_ROOT = "cfg/"

def _configuration_paths(argv):
    """Returns the arguments that name an output path below a configuration's own directory."""
    return [arg for arg in argv if any([not part.startswith(_MAPPED_ROOT) for part in arg.split(_OUTPUT_ROOT)[1:]])]

def _impl(ctx):
    env = analysistest.begin(ctx)
    for mnemonic in ctx.attr.mnemonics:
        actions = actions_with_mnemonic(env, mnemonic)
        asserts.true(env, len(actions) > 0, "no %s action" % mnemonic)
        for action in actions:
            mapped = [arg for arg in action.argv if _OUTPUT_ROOT + _MAPPED_ROOT in arg]
            asserts.true(env, len(mapped) > 0, "%s is not path mapped: %s" % (mnemonic, action.argv))
            asserts.equals(env, [], _configuration_paths(action.argv), "%s is path mapped but keeps configuration paths" % mnemonic)
    return analysistest.end(env)

def path_mapped_actions_rule(config_settings = {}):
    """Returns the path_mapped_actions_test rule for a target analyzed with config_settings."""
    return analysistest.make(
        _impl,
        doc = "Fails unless every action with one of mnemonics is path mapped and keeps no configuration path in its arguments.",
        attrs = {"mnemonics": attr.string_list(mandatory = True, doc = "The mnemonics to check; the target must have an action of each.")},
        config_settings = {"//command_line_option:experimental_output_paths": "strip"} | config_settings,
    )

path_mapped_actions_test = path_mapped_actions_rule()
