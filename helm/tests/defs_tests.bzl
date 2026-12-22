"""helm_library proofs."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/testing:defs.bzl", "target_test")
load("//helm/private:providers.bzl", "HelmChartInfo")

visibility("private")

def _chart_provider_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[HelmChartInfo]
    asserts.equals(env, "helm/tests/fixtures/chart", info.chart_root)
    asserts.equals(env, ctx.attr.expected_release_name, info.release_name)
    asserts.equals(env, "prod", info.namespace)
    asserts.equals(env, ["values-prod.yaml"], [f.basename for f in info.values])
    asserts.equals(env, ["dep-1.0.0.tgz"], [f.basename for f in info.subcharts])
    return analysistest.end(env)

chart_provider_test = analysistest.make(
    _chart_provider_impl,
    attrs = {"expected_release_name": attr.string(mandatory = True)},
)

def _external_chart_provider_impl(env, target):
    info = target[HelmChartInfo]
    asserts.equals(env, "helm/tests/consumer", info.chart_root)
    asserts.equals(env, "release", info.release_name)
    asserts.equals(env, "default", info.namespace)

external_chart_provider_test = target_test(_external_chart_provider_impl)
