"""Analysis test for the clippy config dx binds in .dx/bazelrc."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")

visibility("private")

def _bound_file_impl(ctx):
    env = analysistest.begin(ctx)
    files = analysistest.target_under_test(env)[DefaultInfo].files.to_list()
    asserts.equals(env, [ctx.attr.expected], [str(f.owner) for f in files])
    return analysistest.end(env)

_bound_file_test = analysistest.make(
    _bound_file_impl,
    attrs = {"expected": attr.string()},
)

def clippy_config_tests(name):
    """Checks the clippy setting reads the root clippy.toml."""
    native.filegroup(
        name = name + "_setting",
        testonly = True,
        srcs = ["//config:clippy_toml"],
    )
    _bound_file_test(
        name = name + "_root",
        size = "small",
        target_under_test = name + "_setting",
        expected = str(Label("@dx_workspace//:clippy.toml")),
    )
    native.test_suite(
        name = name,
        tests = [name + "_root"],
    )
