"""Analysis tests for what the Elixir compile action is given."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//elixir:defs.bzl", "elixir_app")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

def _compile_impl(ctx):
    env = analysistest.begin(ctx)
    actions = actions_with_mnemonic(env, "ELIXIRC")
    asserts.equals(env, 1, len(actions), "expected one ELIXIRC action")
    action = actions[0]
    inputs = [f.short_path for f in action.inputs.to_list()]
    if ctx.attr.dep:
        found = [p for p in inputs if ctx.attr.dep in p]
        asserts.equals(env, ctx.attr.dep_present, len(found) > 0, "ELIXIRC inputs: " + str(inputs))

        roots = [action.argv[i + 1] for i in range(len(action.argv) - 1) if action.argv[i] == "--erl-libs"]
        named = [root for root in roots if "/dx_erl_libs/" in root and ctx.attr.dep in root]
        asserts.equals(env, ctx.attr.dep_present, len(named) > 0, "ELIXIRC ERL_LIBS roots: " + str(roots))
    if ctx.attr.flag:
        script = " ".join(action.argv)
        asserts.true(env, ctx.attr.flag in script, "ELIXIRC argv lacks " + ctx.attr.flag)
    if ctx.attr.app:
        app_inputs = [p for p in inputs if p.endswith("/" + ctx.attr.app)]
        asserts.equals(env, 1, len(app_inputs), "ELIXIRC inputs lack " + ctx.attr.app + ": " + str(inputs))
        outputs = action.outputs.to_list()
        asserts.equals(env, ["ebin"], [f.basename for f in outputs if f.is_directory], "ELIXIRC outputs: " + str(outputs))
        asserts.equals(env, outputs, analysistest.target_under_test(env)[DefaultInfo].files.to_list())
    return analysistest.end(env)

_compile_test = analysistest.make(_compile_impl, attrs = {
    "app": attr.string(),
    "dep": attr.string(),
    "dep_present": attr.bool(),
    "flag": attr.string(),
})

def elixir_compile_test(name, target, app = "", dep = "", dep_present = False, flag = "", **kwargs):
    """Checks the flag, the dependency files and the .app file of the compile of target."""
    _compile_test(
        name = name,
        size = "small",
        target_under_test = target,
        app = app,
        dep = dep,
        dep_present = dep_present,
        flag = flag,
        **kwargs,
    )

def elixir_undeclared_dep_test(name, srcs, dep, **kwargs):
    """Checks that an app whose `srcs` call dep, without listing it in deps, does not get it as an input."""
    elixir_app(
        name = name + "_app",
        srcs = srcs,
        app_version = "1.0.0",
        tags = [
            "manual",
            "negative-fixture",
            "no-typecheck",
        ],
    )
    elixir_compile_test(
        name = name,
        target = name + "_app_upstream_beam_files",
        dep = dep,
        dep_present = False,
        **kwargs,
    )
