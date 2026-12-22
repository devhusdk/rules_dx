"""Analysis tests of the OpenAPI client actions."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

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

def _python_client_config_impl(ctx):
    env = analysistest.begin(ctx)
    got = analysistest.target_under_test(env)[DefaultInfo].files.to_list()[0].root.path
    want = ctx.attr.reference[DefaultInfo].files.to_list()[0].root.path
    asserts.equals(env, want, got, "the client forks the configuration of a dep_group consumer")
    return analysistest.end(env)

python_client_config_test = analysistest.make(
    _python_client_config_impl,
    attrs = {
        "reference": attr.label(mandatory = True, doc = "The client in the configuration of the test."),
    },
    config_settings = {
        str(Label("@rules_py//uv/private/constraints/dep_group:dep_group")): "dx-python-tools",
        str(Label("@rules_py//uv/private/constraints/dep_group:baseline")): "",
    },
)
