"""Analysis test that a docs action runs its dx subcommand shim."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "strip_exe")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility(["//tools/docs/avro/fixture", "//tools/docs/d/fixture", "//tools/docs/dart/fixture", "//tools/docs/fortran/fixture", "//tools/docs/lua/fixture", "//tools/docs/perl/fixture", "//tools/docs/site", "//tools/docs/zig/fixture"])

def _is_shim(arg, subcommand):
    return strip_exe(arg).endswith("/" + subcommand)

def _dx_extract_test_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, ctx.attr.mnemonic)
    asserts.equals(env, 1, len(actions), "actions with mnemonic " + ctx.attr.mnemonic)
    if actions:
        argv = actions[0].argv
        found = [i for i, arg in enumerate(argv) if _is_shim(arg, ctx.attr.subcommand)]
        asserts.true(env, len(found) > 0, "no " + ctx.attr.subcommand + " shim in " + str(argv))
        if found:
            at = found[0] + 1 + ctx.attr.skip
            asserts.equals(env, ctx.attr.subcommand, argv[at] if at < len(argv) else None)
            asserts.true(env, ctx.attr.skip > 0 or found[0] == 0, "action runs " + argv[0])
    return analysistest.end(env)

dx_extract_test = analysistest.make(
    _dx_extract_test_impl,
    attrs = {
        "mnemonic": attr.string(mandatory = True, doc = "Mnemonic of the action under test."),
        "skip": attr.int(doc = "Arguments between the shim and the subcommand."),
        "subcommand": attr.string(mandatory = True, doc = "dx subcommand the action runs."),
    },
)
