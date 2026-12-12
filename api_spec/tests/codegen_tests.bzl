"""Analysis tests of the OpenAPI client actions."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

def _go_client_action_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "OpenapiGoClient")
    asserts.true(env, len(actions) > 0, "no OpenapiGoClient action")
    action = actions[0]
    asserts.equals(env, {"GOFLAGS": "-mod=mod", "GOPROXY": "off"}, action.env)
    argv = action.argv
    for arg in argv:
        asserts.false(env, arg.startswith("/"), "absolute argument " + arg)
        asserts.false(env, "$" in arg, "shell variable in argument " + arg)
    for flag, value in ctx.attr.expected.items():
        asserts.true(env, flag in argv, "missing " + flag)
        if flag in argv:
            asserts.equals(env, value, argv[argv.index(flag) + 1], flag)
    return analysistest.end(env)

go_client_action_test = analysistest.make(
    _go_client_action_impl,
    attrs = {
        "expected": attr.string_dict(mandatory = True, doc = "Generator flags and the value each must carry."),
    },
)
