"""Tests that an analysis test builds its target in the configuration a plain transition with the same settings gives."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

_SETTINGS = {"//command_line_option:compilation_mode": "opt"}

def _probe_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "")
    return [DefaultInfo(files = depset([out]))]

root_probe = rule(
    implementation = _probe_impl,
    doc = "Writes one file, so dependents can read the output root of its configuration.",
)

_plain_transition = transition(
    implementation = lambda _settings, _attr: _SETTINGS,
    inputs = [],
    outputs = _SETTINGS.keys(),
)

def _root(target):
    return target[DefaultInfo].files.to_list()[0].root.path

def _plain_transition_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, _root(ctx.attr.plain[0]), _root(analysistest.target_under_test(env)), "config_settings put the target under test in a configuration of its own")
    return analysistest.end(env)

plain_transition_test = analysistest.make(
    _plain_transition_test_impl,
    attrs = {"plain": attr.label(doc = "The target under test behind a plain transition with the same settings.", cfg = _plain_transition, mandatory = True)},
    config_settings = _SETTINGS,
)
