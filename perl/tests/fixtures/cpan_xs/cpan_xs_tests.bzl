"""Analysis tests for which programs the build compiles to find C code they need."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

_CheckInfo = provider(doc = "The check a program depends on.", fields = {"mnemonics": "The actions of its validation."})

def _check_aspect_impl(_target, ctx):
    check = ctx.rule.attr.program_check
    validated = getattr(check[OutputGroupInfo], "_validation", depset()).to_list() if OutputGroupInfo in check else []
    return [_CheckInfo(mnemonics = [action.mnemonic for action in check.actions if [out for out in action.outputs.to_list() if out in validated]])]

_check_aspect = aspect(implementation = _check_aspect_impl)

def _program_checked_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ["PerlXsCheck"] if ctx.attr.checked else [], analysistest.target_under_test(env)[_CheckInfo].mnemonics)
    return analysistest.end(env)

program_checked_test = analysistest.make(
    _program_checked_impl,
    doc = "Checks whether a build of a program compiles it to find C code it needs.",
    attrs = {"checked": attr.bool(mandatory = True, doc = "Whether it does.")},
    extra_target_under_test_aspects = [_check_aspect],
)
