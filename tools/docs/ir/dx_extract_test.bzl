"""Analysis test that a docs action runs its dx subcommand shim."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "strip_exe")

visibility(["//tools/docs/avro/fixture", "//tools/docs/beam", "//tools/docs/d/fixture", "//tools/docs/dart/fixture", "//tools/docs/fortran/fixture", "//tools/docs/lua/fixture", "//tools/docs/perl/fixture", "//tools/docs/site", "//tools/docs/zig/fixture"])

_DocsActionsInfo = provider(
    doc = "The actions behind one docs target.",
    fields = {"actions": "List[Action]: those of the documented library for a <name>.docs target, else those of the target itself."},
)

def _docs_actions_aspect_impl(target, ctx):
    return [_DocsActionsInfo(actions = getattr(ctx.rule.attr, "_target", target).actions)]

docs_actions_aspect = aspect(
    doc = "Collects the actions behind a docs target.",
    implementation = _docs_actions_aspect_impl,
)

def docs_actions_with_mnemonic(env, mnemonic):
    """Returns the actions with the mnemonic behind the docs target under test. The test needs docs_actions_aspect."""
    return [a for a in analysistest.target_under_test(env)[_DocsActionsInfo].actions if a.mnemonic == mnemonic]

def _is_shim(arg, subcommand):
    return strip_exe(arg).endswith("/" + subcommand)

def _dx_extract_test_impl(ctx):
    env = analysistest.begin(ctx)
    actions = docs_actions_with_mnemonic(env, ctx.attr.mnemonic)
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
    extra_target_under_test_aspects = [docs_actions_aspect],
)
