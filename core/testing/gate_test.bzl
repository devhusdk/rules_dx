"""Analysis tests for the constraints a target_compatible_with gate resolves to."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_analysistest.bzl", "platform_analysistest")

visibility(["//apple/tests", "//cc/tests", "//cmake/tests", "//core/tests", "//cuda/tests", "//deploy/private/symbols/fixture", "//msix/tests", "//ocaml/tests", "//python/tests", "//rust/tests"])

_GateInfo = provider(doc = "The constraints a gate resolved to.", fields = ["labels"])

def _gate_probe_impl(ctx):
    return [_GateInfo(labels = [str(target.label) for target in ctx.attr.gate])]

gate_probe = rule(
    implementation = _gate_probe_impl,
    doc = "Reports the constraints `gate` resolves to.",
    attrs = {"gate": attr.label_list()},
)

def _gate_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.expected, analysistest.target_under_test(env)[_GateInfo].labels)
    return analysistest.end(env)

def gate_test_rule(config_settings):
    """Returns a test rule that checks the `expected` constraints of a gate_probe under `config_settings`."""
    return platform_analysistest(
        _gate_test_impl,
        attrs = {"expected": attr.string_list()},
        config_settings = config_settings,
    )
