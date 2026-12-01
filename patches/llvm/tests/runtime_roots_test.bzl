"""Tests that runtimes built for two platforms of one name get an output root each."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

RuntimeRootsInfo = provider(
    doc = "Output roots of the files of each runtime.",
    fields = {"roots": "List with the sorted output roots of each runtime."},
)

def _runtime_roots_impl(ctx):
    return [RuntimeRootsInfo(roots = [
        sorted({file.root.path: None for file in runtime[DefaultInfo].files.to_list()}.keys())
        for runtime in ctx.attr.runtimes
    ])]

runtime_roots = rule(
    implementation = _runtime_roots_impl,
    doc = "Reports the output roots of each runtime.",
    attrs = {"runtimes": attr.label_list(doc = "Runtimes to report.", mandatory = True)},
)

def _runtime_roots_test_impl(ctx):
    env = analysistest.begin(ctx)
    roots = analysistest.target_under_test(env)[RuntimeRootsInfo].roots
    asserts.true(env, all(roots), "a runtime has no outputs: " + repr(roots))
    every = [root for runtime in roots for root in runtime]
    asserts.equals(env, len(every), len({root: None for root in every}), "runtimes share an output root: " + repr(roots))
    return analysistest.end(env)

runtime_roots_test = analysistest.make(_runtime_roots_test_impl)

runtime_roots_macos_test = analysistest.make(
    _runtime_roots_test_impl,
    config_settings = {"//command_line_option:macos_minimum_os": "14.0"},
)
