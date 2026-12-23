"""Tests that runtimes built for two platforms of one name or of other runtime constraints get an output root each, that runtimes of one runtime platform and import libraries share one, and that few targets make the import libraries."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "target_test")

visibility("private")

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

def _runtime_roots_test_impl(env, target):
    roots = target[RuntimeRootsInfo].roots
    asserts.true(env, all(roots), "a runtime has no outputs: " + repr(roots))
    every = [root for runtime in roots for root in runtime]
    asserts.equals(env, len(every), len({root: None for root in every}), "runtimes share an output root: " + repr(roots))

runtime_roots_test = target_test(_runtime_roots_test_impl)

runtime_roots_macos_test = target_test(
    _runtime_roots_test_impl,
    config_settings = {"//command_line_option:macos_minimum_os": "14.0"},
)

def _shared_roots_test_impl(env, target):
    roots = target[RuntimeRootsInfo].roots
    asserts.true(env, all(roots), "a runtime has no outputs: " + repr(roots))
    asserts.equals(env, [roots[0]] * len(roots), roots, "runtimes are built once per consumer")

shared_roots_test = target_test(_shared_roots_test_impl)

def _batched_libraries_test_impl(env, target):
    libraries = target[DefaultInfo].files.to_list()
    makers = {library.owner: None for library in libraries}
    asserts.true(env, len(libraries) > 1000, "only {} import libraries".format(len(libraries)))
    asserts.true(env, len(makers) < 20, "{} targets make {} import libraries".format(len(makers), len(libraries)))

batched_libraries_test = target_test(_batched_libraries_test_impl)
