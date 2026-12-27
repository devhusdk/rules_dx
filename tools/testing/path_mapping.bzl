"""An analysis test that actions name no output path of their own configuration, so configurations share them."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility(["//android/tests", "//api_spec/tests", "//apple/tests", "//avro/tests", "//capnproto/tests", "//d/tests", "//elixir/tests/conformance", "//erlang/tests", "//erlang/tests/conformance", "//flatbuffers/tests", "//julia/tests/fixtures/hello", "//ocaml/tests/fixtures/negative", "//patches/rules_go/tests", "//patches/rules_jvm_external", "//ruby/tests", "//rust/tests/fixtures/wasm_bindgen", "//scala/tests/conformance", "//thrift/tests", "//zig/tests"])

_OUTPUT_ROOT = "bazel-out/"

_MAPPED_ROOT = "cfg/"

def _configuration_paths(argv):
    """Returns the arguments that name an output path below a configuration's own directory."""
    return [arg for arg in argv if any([not part.startswith(_MAPPED_ROOT) for part in arg.split(_OUTPUT_ROOT)[1:]])]

def _impl(ctx):
    env = analysistest.begin(ctx)
    for mnemonic in ctx.attr.mnemonics:
        actions = [action for action in analysistest.target_under_test(env).actions if action.mnemonic == mnemonic]
        asserts.true(env, len(actions) > 0, "no %s action" % mnemonic)
        for action in actions:
            mapped = [arg for arg in action.argv if _OUTPUT_ROOT + _MAPPED_ROOT in arg]
            asserts.true(env, len(mapped) > 0, "%s is not path mapped: %s" % (mnemonic, action.argv))
            asserts.equals(env, [], _configuration_paths(action.argv), "%s is path mapped but keeps configuration paths" % mnemonic)
            asserts.equals(env, [], _configuration_paths(action.env.values()), "%s is path mapped but its environment keeps configuration paths" % mnemonic)
    return analysistest.end(env)

def path_mapped_actions_rule(config_settings = {}, aspects = [], attrs = {}):
    """Returns the path_mapped_actions_test rule for a target analyzed with config_settings and aspects; attrs holds the attributes the aspects read."""
    return analysistest.make(
        _impl,
        doc = "Fails unless every action with one of mnemonics is path mapped and keeps no configuration path in its arguments and environment.",
        attrs = {"mnemonics": attr.string_list(mandatory = True, doc = "The mnemonics to check; the target must have an action of each.")} | attrs,
        config_settings = {"//command_line_option:experimental_output_paths": "strip"} | config_settings,
        extra_target_under_test_aspects = aspects,
    )

path_mapped_actions_test = path_mapped_actions_rule()
